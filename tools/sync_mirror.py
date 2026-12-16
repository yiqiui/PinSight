#!/usr/bin/env python3
"""Keep cnb.cool/yiqiui/PinSight and github.com/yiqiui/PinSight in step.

Both directions run in the CNB pipeline, which is the one place that holds a
credential able to write to GitHub (GITHUB_SYNC_TOKEN, imported from a secret
repository - see README, "Two repositories, one source"). Nothing runs on
GitHub's side to push code here; GitHub only builds and publishes.

  --direction to-cnb     pulls GitHub's main + tags and makes CNB match.
  --direction to-github  pushes CNB's main + tags to GitHub. A tag GitHub
                         already has is reported, never rewritten.
  --direction both       pull, then push - the same two stages the CNB sync job
                         runs (kept separate there so a missing token fails only
                         the last one). Pulling first is what makes a commit
                         that only existed on GitHub travel in the merge that
                         brings it here.

Only code and tags are mirrored. Release objects and their build artefacts are
not: `.github/workflows/release.yml` publishes them on GitHub, and that stays
the only place they are produced or listed. Build outputs are not source, and
mirroring them means copying binaries and re-uploading them on every run.

Code flows both ways: whichever side is ahead wins, and when both moved the
scripts merge (never force-push) so repeated runs converge and can never
oscillate. Each repository keeps its own CI (`.cnb.yml` here, `.github/
workflows/ci.yml` there): those files are ordinary source and travel with the
code, they just do not run each other's pipelines.

Needs git + python3 (stdlib only). The script also reads CNB_REPO_SLUG, which
every CNB pipeline injects, and GITHUB_SYNC_TOKEN, which the sync job imports."""

from __future__ import annotations

import argparse
import atexit
import os
import subprocess
import sys
import tempfile
import time

GITHUB_SLUG = os.environ.get("PINSIGHT_GITHUB_SLUG", "yiqiui/PinSight")
CNB_SLUG = os.environ.get("PINSIGHT_CNB_SLUG") or os.environ.get("CNB_REPO_SLUG", "yiqiui/PinSight")
# The URLs are derived from the slugs so a fork only has to set those two.
# Both can be overridden outright, which is how the merge paths are tested
# against throwaway local repos (see tools/test_sync_mirror.py).
GITHUB_URL = os.environ.get("PINSIGHT_GITHUB_URL") or f"https://github.com/{GITHUB_SLUG}.git"
CNB_URL = os.environ.get("PINSIGHT_CNB_URL") or f"https://cnb.cool/{CNB_SLUG}.git"
# Write access to github.com. Absent on a dev box (where the push half is a
# no-op against local test repos) and required in the CNB pipeline.
GITHUB_TOKEN = next(
    (v.strip() for v in (os.environ.get(n, "") for n in ("GITHUB_SYNC_TOKEN", "GH_TOKEN")) if v.strip()),
    "",
)
# True when the GitHub remote really is github.com over the network, i.e. when
# a push there needs the token. Tests point the URLs at local bare repos.
GITHUB_HOSTED = GITHUB_URL.startswith(("https://github.com/", "git@github.com:"))

IDENTITY = ("PinSight Sync", "sync@pinsight.invalid")
# `-c` arguments that let git authenticate against github.com; filled in by
# install_github_credential().
CRED_ARGS: list[str] = []


def log(msg: str) -> None:
    print(f"[mirror] {msg}", flush=True)


def fail(msg: str, code: int = 1):
    print(f"[mirror] ERROR: {msg}", file=sys.stderr, flush=True)
    raise SystemExit(code)


def install_github_credential(token: str) -> None:
    """Hand git the GitHub token through a throwaway credential file.

    Not through the remote URL, which `git remote -v` and every error message
    that echoes the command would print straight into the build log.
    """
    fd, path = tempfile.mkstemp(prefix="pinsight-gh-cred-")
    with os.fdopen(fd, "w") as fh:
        fh.write(f"https://x-access-token:{token}@github.com\n")
    os.chmod(path, 0o600)
    # Scoped to github.com: CNB's own credentials stay whatever the runner set
    # up, and a local test remote can never be handed a GitHub token.
    CRED_ARGS.extend(["-c", f"credential.https://github.com.helper=store --file={path}"])
    # The runner is thrown away after the build, but a stray file holding a
    # live PAT is not something to leave lying around on a dev box either.
    atexit.register(lambda: os.path.exists(path) and os.unlink(path))


def git(*args: str, check: bool = True) -> subprocess.CompletedProcess:
    # GIT_TERMINAL_PROMPT=0: a missing or rejected credential must fail fast
    # instead of blocking a 1-CPU runner on a password prompt nobody sees.
    proc = subprocess.run(
        ["git", *CRED_ARGS, *args],
        capture_output=True, text=True, env=dict(os.environ, GIT_TERMINAL_PROMPT="0"),
    )
    if check and proc.returncode != 0:
        tail = (proc.stderr or proc.stdout or "").strip()
        fail(f"git {' '.join(args)} failed ({proc.returncode}): {tail}")
    return proc


def git_out(*args: str) -> str:
    return git(*args).stdout.strip()


def is_ancestor(older: str, newer: str) -> bool:
    return git("merge-base", "--is-ancestor", older, newer, check=False).returncode == 0


def commit_env() -> dict:
    """Identity for sync merge commits, set per-invocation.

    Not via `git config`: the CI checkout carries the triggering user's name,
    and a merge written by the sync should be recognisable as one. GPG signing
    is switched off too - the runner has no key for this identity, and a merge
    that cannot be signed must not be mistaken for a conflict.
    """
    env = dict(os.environ)
    env["GIT_AUTHOR_NAME"] = env["GIT_COMMITTER_NAME"] = IDENTITY[0]
    env["GIT_AUTHOR_EMAIL"] = env["GIT_COMMITTER_EMAIL"] = IDENTITY[1]
    env["GIT_CONFIG_COUNT"] = env.get("GIT_CONFIG_COUNT", "0")
    return env


def git_commit(*args: str) -> subprocess.CompletedProcess:
    # `-c commit.gpgsign=false` keeps a dev box that signs by default, or a
    # runner with no key, from turning a clean merge into a failure.
    return subprocess.run(
        ["git", "-c", "commit.gpgsign=false", *args],
        capture_output=True, text=True, env=commit_env(),
    )


def add_remote(name: str, url: str) -> None:
    if name in git_out("remote").split():
        git("remote", "set-url", name, url)
    else:
        git("remote", "add", name, url)


def normalize_url(url: str) -> str:
    """host + path only: schemed, credential-bearing and `.git`-suffixed
    spellings of the same repository all have to compare equal - a CI checkout
    URL may carry a token and does not end in `.git`."""
    u = url.strip()
    if "://" in u:
        u = u.split("://", 1)[1]
        u = u.split("@", 1)[-1]
    elif "@" in u and ":" in u.split("@", 1)[1]:
        # scp-like: git@cnb.cool:yiqiui/PinSight.git
        u = u.split("@", 1)[1].replace(":", "/", 1)
    return u.rstrip("/").removesuffix(".git").lower()


def cnb_source() -> str:
    """Remote name to read CNB from - `origin` when that already IS CNB.

    A CNB pipeline clones cnb.cool and hangs the checkout's credentials on
    `origin`. A second remote built from the same URL would fetch anonymously
    and fail on a private repository.
    """
    if "origin" in git_out("remote").split():
        if normalize_url(git_out("remote", "get-url", "origin")) == normalize_url(CNB_URL):
            return "origin"
    add_remote("pinsight-cnb", CNB_URL)
    return "pinsight-cnb"


def fetch_remote(name: str, url: str, tag_dest: str) -> None:
    """Fetch `main` and every tag from the other side (read-only).

    `tag_dest` keeps the other side's tags out of refs/tags/*, so a CNB tag can
    never clobber the local tag of the same name that we may have to push.
    """
    if name != "origin":
        add_remote(name, url)
    git(
        "fetch",
        "--no-tags",
        "--prune",
        name,
        f"+refs/heads/main:refs/remotes/{name}/main",
        f"+refs/tags/*:refs/{tag_dest}/*",
    )


def ensure_on_main() -> None:
    if git_out("rev-parse", "--abbrev-ref", "HEAD") == "main":
        return
    if git_out("rev-parse", "refs/heads/main") and git("symbolic-ref", "-q", "HEAD", check=False).returncode == 0:
        git("checkout", "main")
    else:
        # CI checkouts are detached; the commit we were handed IS main here.
        git("checkout", "-B", "main", "HEAD")


def sync_main(source: str, push_remote: str, dry_run: bool) -> str:
    """Make local main include `source`'s main, then push it to `push_remote`.

    Pulling and pushing are separate decisions on purpose: with `--direction
    both` the push target (GitHub) and the pull source (GitHub) are the same
    remote, and a merge created on top of it has to be pushed even though the
    pull itself was a no-op.
    """
    ensure_on_main()
    local = git_out("rev-parse", "refs/heads/main")
    remote = git_out("rev-parse", f"refs/remotes/{source}/main")

    if local == remote:
        log(f"main: identical to {source} ({local[:8]})")
    elif is_ancestor(remote, local):
        ahead = git_out("rev-list", "--count", f"{remote}..{local}")
        log(f"main: local is {ahead} commit(s) ahead of {source} - nothing to pull")
    elif is_ancestor(local, remote):
        log(f"main: fast-forward to {source} {remote[:8]}")
        if not dry_run:
            git("merge", "--ff-only", "--no-edit", f"refs/remotes/{source}/main")
    else:
        log(f"main: diverged from {source}; merging {remote[:8]} into {local[:8]}")
        if dry_run:
            return "merge"
        merged = git_commit("merge", "--no-edit", "-m", f"merge: sync {source} main ({remote[:8]})", f"refs/remotes/{source}/main")
        if merged.returncode != 0:
            conflicted = git_out("diff", "--name-only", "--diff-filter=U")
            git("merge", "--abort", check=False)
            fail(
                "both sides changed the same lines; resolve by hand:\n  "
                + conflicted.replace("\n", "\n  "),
                3,
            )
        log(f"main: merged -> {git_out('rev-parse', 'refs/heads/main')[:8]}")

    # Where the other side stands right now. A no-op pull still leaves work to
    # push when the merge above was made locally.
    head = git_out("rev-parse", "refs/heads/main")
    dest = remote_head(push_remote)
    if dest == head:
        log(f"main: {push_remote} already has {head[:8]}")
        return "identical"
    if dry_run:
        log(f"main: would push {head[:8]} to {push_remote}")
        return "pushed"

    push = git("push", push_remote, "refs/heads/main:refs/heads/main", check=False)
    if push.returncode != 0:
        hint = ""
        if "workflow" in push.stderr:
            hint = (
                "\n  GitHub refuses a push that touches .github/workflows/* unless the token may write"
                "\n  workflows. Give the fine-grained PAT `Workflows: read and write` (next to"
                "\n  `Contents: read and write`), or nothing that changes a workflow file can arrive."
            )
        fail(f"push of main to {push_remote} failed: {push.stderr.strip()}{hint}")
    log(f"main: pushed to {push_remote} ({head[:8]})")
    return "pushed"


def remote_head(remote: str) -> str:
    """`main` on `remote` as it stands now, or "" when it has none yet."""
    out = git("ls-remote", remote, "refs/heads/main", check=False).stdout.split()
    return out[0] if out else ""


def remote_tag_sha(remote: str, tag: str) -> str:
    """The commit a tag points at on `remote`, or "" when it has no such tag."""
    out = git("ls-remote", remote, f"refs/tags/{tag}", f"refs/tags/{tag}^{{}}", check=False).stdout.splitlines()
    peeled = [line.split()[0] for line in out if line.endswith("^{}")]
    plain = [line.split()[0] for line in out if not line.endswith("^{}")]
    return (peeled or plain or [""])[0]


def refs_under(prefix: str) -> dict:
    """tag name -> commit sha for every tag we fetched into `refs/<prefix>/`.

    `lstrip=2` drops `refs/<prefix>/`, leaving the tag name as the other side
    spells it; the `^{commit}` peel resolves annotated tags to the commit they
    point at, which is what the compare and the push both need.
    """
    out = {}
    fmt = "%(refname:lstrip=2)\t%(objectname)"
    for line in git_out("for-each-ref", f"--format={fmt}", f"refs/{prefix}").splitlines():
        name, _, sha = (part.strip() for part in line.partition("\t"))
        if name and sha:
            out[name] = git_out("rev-parse", f"{sha}^{{commit}}")
    return out


def sync_tags(direction: str, push_remote: str, dry_run: bool) -> None:
    """Tags travel GitHub -> CNB only; GitHub's own tags are never rewritten.

    The source side's tags (`refs/gh-tags/*` or `refs/cnb-tags/*`) are compared
    against what the destination already has, one `ls-remote` per tag.
    """
    source = "gh-tags" if direction == "to-cnb" else "cnb-tags"
    dest_name = "CNB" if direction == "to-cnb" else "GitHub"
    tags = refs_under(source)
    pushed, conflicts = [], []
    for tag, sha in sorted(tags.items()):
        have = remote_tag_sha(push_remote, tag)
        if have == sha:
            continue
        if have and direction == "to-github":
            # GitHub's release assets were built from `have`; a force-push
            # would detach them. Report and leave it to a human.
            conflicts.append(f"{tag} (GitHub {have[:8]} vs CNB {sha[:8]})")
            continue
        pushed.append(tag)
        if not dry_run:
            git("push", "--force", push_remote, f"refs/{source}/{tag}:refs/tags/{tag}")
    if pushed:
        log(f"tags: {'would push' if dry_run else 'pushed'} {', '.join(pushed)} -> {dest_name}")
    if conflicts:
        log(f"tags: {dest_name} already has {', '.join(conflicts)} - left alone")
    if not pushed and not conflicts:
        log(f"tags: {len(tags)} tag(s), {dest_name} already matches")


def require_github_token(what: str) -> None:
    """GitHub needs a token to be pushed to; say so in plain words if missing.

    The pipeline only carries CNB_TOKEN, so this half is the one thing that
    depends on a credential someone had to add: `GITHUB_SYNC_TOKEN` imported
    from the secret repository (see README, "Two repositories, one source").
    """
    if GITHUB_TOKEN or not GITHUB_HOSTED:
        return
    fail(
        f"{what} needs a GitHub token: GITHUB_SYNC_TOKEN is empty.\n"
        "  Add a fine-grained PAT (contents: read+write) for "
        f"{GITHUB_SLUG} to the secret repository file imported by .cnb.yml.",
        4,
    )


def sync_to_cnb(dry_run: bool, no_code: bool) -> None:
    fetch_remote("pinsight-github", GITHUB_URL, "gh-tags")
    if no_code:
        return
    sync_main("pinsight-github", "origin", dry_run)
    sync_tags("to-cnb", "origin", dry_run)


def sync_to_github(dry_run: bool, no_code: bool) -> None:
    require_github_token("pushing to GitHub")
    # Its own remote rather than `origin`: in the CNB pipeline origin IS this
    # repository, so a push to origin would be a push to where we already are.
    add_remote("pinsight-github", GITHUB_URL)
    cnb = cnb_source()
    fetch_remote(cnb, CNB_URL, "cnb-tags")
    if no_code:
        return
    sync_main(cnb, "pinsight-github", dry_run)
    sync_tags("to-github", "pinsight-github", dry_run)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--direction", choices=["to-cnb", "to-github", "both"], required=True)
    ap.add_argument("--dry-run", action="store_true", help="report what would change, change nothing")
    ap.add_argument("--no-code", action="store_true", help="skip main and tags")
    args = ap.parse_args()

    started = time.time()
    if GITHUB_TOKEN and GITHUB_HOSTED:
        install_github_credential(GITHUB_TOKEN)

    if args.direction == "to-cnb":
        sync_to_cnb(args.dry_run, args.no_code)
    elif args.direction == "to-github":
        sync_to_github(args.dry_run, args.no_code)
    else:
        # Same order and same commands as the sync job in `.cnb.yml`, which
        # runs this as two stages so a missing token fails only the last one:
        # pull, then push.
        sync_to_cnb(args.dry_run, args.no_code)
        sync_to_github(args.dry_run, args.no_code)

    log(f"done in {time.time() - started:.1f}s")
    return 0


if __name__ == "__main__":
    sys.exit(main())
