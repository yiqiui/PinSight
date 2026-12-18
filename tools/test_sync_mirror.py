#!/usr/bin/env python3
"""Exercise tools/sync_mirror.py's git half against throwaway local repos.

Everything that decides *what* gets pushed is covered here. Run with:
python3 tools/test_sync_mirror.py
"""

from __future__ import annotations

import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPT = os.path.join(HERE, "sync_mirror.py")
IDENTITY = {
    "GIT_AUTHOR_NAME": "t", "GIT_AUTHOR_EMAIL": "t@example.invalid",
    "GIT_COMMITTER_NAME": "t", "GIT_COMMITTER_EMAIL": "t@example.invalid",
}


def git(cwd: str, *args: str, check: bool = True) -> subprocess.CompletedProcess:
    # `-c commit.gpgsign=false`: the dev box may sign by default, the throwaway
    # repos here have no key.
    env = dict(os.environ, **IDENTITY)
    proc = subprocess.run(
        ["git", "-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false", *args],
        cwd=cwd, capture_output=True, text=True, env=env,
    )
    if check and proc.returncode != 0:
        raise AssertionError(f"git {' '.join(args)} -> {proc.returncode}\n{proc.stderr}")
    return proc


def head(cwd: str, ref: str = "HEAD") -> str:
    return git(cwd, "rev-parse", ref).stdout.strip()


def commit(cwd: str, name: str, content: str, message: str) -> str:
    with open(os.path.join(cwd, name), "w") as fh:
        fh.write(content)
    git(cwd, "add", name)
    git(cwd, "commit", "-q", "-m", message)
    return head(cwd)


def run(direction: str, work: str, cnb: str, gh: str, *extra: str, token: str = "") -> subprocess.CompletedProcess:
    """Run the mirror against local bare repos.

    A dev box may well have GITHUB_SYNC_TOKEN / GH_TOKEN exported; drop both so
    a test never depends on, or leaks, the real credential.
    """
    env = {k: v for k, v in os.environ.items() if k not in ("GITHUB_SYNC_TOKEN", "GH_TOKEN")}
    env.update(IDENTITY)
    env["PINSIGHT_CNB_URL"] = cnb
    env["PINSIGHT_GITHUB_URL"] = gh
    if token:
        env["GITHUB_SYNC_TOKEN"] = token
    # Git-half tests stay offline: skip the GitHub -> CNB Release mirror (which
    # needs CNB_TOKEN / api.github.com). Release behaviour is checked by source
    # inspection in test_release_one_way / test_github_api_auth.
    return subprocess.run(
        [sys.executable, SCRIPT, "--direction", direction, "--no-releases", *extra],
        cwd=work, capture_output=True, text=True, env=env,
    )


def setup(root: str) -> tuple[str, str, str]:
    """cnb bare, gh bare, and a work clone whose origin is cnb."""
    cnb = os.path.join(root, "cnb.git")
    gh = os.path.join(root, "gh.git")
    work = os.path.join(root, "work")
    git(root, "init", "-q", "--bare", "-b", "main", cnb)
    git(root, "init", "-q", "--bare", "-b", "main", gh)
    git(root, "init", "-q", "-b", "main", work)
    git(work, "remote", "add", "origin", cnb)
    commit(work, "a.txt", "one\n", "seed")
    git(work, "push", "-q", "origin", "main")
    git(work, "push", "-q", gh, "main")
    return cnb, gh, work


def check(cond: bool, msg: str) -> None:
    print(("  ok   " if cond else "  FAIL ") + msg)
    if not cond:
        raise SystemExit(1)


def test_fast_forward(root: str) -> None:
    print("fast-forward: GitHub is ahead of CNB")
    cnb, gh, work = setup(root)
    # A second clone of GitHub makes a commit GitHub-only.
    other = os.path.join(root, "other")
    git(root, "clone", "-q", gh, other)
    git(other, "checkout", "-q", "main")
    upstream = commit(other, "b.txt", "from github\n", "gh: add b")
    git(other, "push", "-q", "origin", "main")

    r = run("to-cnb", work, cnb, gh)
    check(r.returncode == 0, f"exit 0 (got {r.returncode})\n{r.stderr}")
    check(head(cnb, "refs/heads/main") == upstream, "CNB main now equals GitHub's commit")

    r = run("to-cnb", work, cnb, gh)
    check(r.returncode == 0 and "identical" in r.stdout, "second run is a no-op")


def test_merge(root: str) -> None:
    print("merge: both sides moved, no overlap")
    cnb, gh, work = setup(root)
    other = os.path.join(root, "other")
    git(root, "clone", "-q", gh, other)
    git(other, "checkout", "-q", "main")
    theirs = commit(other, "from-gh.txt", "gh\n", "gh: file")
    git(other, "push", "-q", "origin", "main")

    ours = commit(work, "from-cnb.txt", "cnb\n", "cnb: file")
    git(work, "push", "-q", "origin", "main")
    check(head(cnb, "refs/heads/main") == ours, "CNB is at the CNB-only commit")

    r = run("to-cnb", work, cnb, gh)
    check(r.returncode == 0, f"exit 0 (got {r.returncode})\n{r.stderr}")
    merged = head(cnb, "refs/heads/main")
    check(merged not in (ours, theirs), "a merge commit was pushed")
    check(git(cnb, "merge-base", "--is-ancestor", ours, merged, check=False).returncode == 0, "keeps the CNB commit")
    check(git(cnb, "merge-base", "--is-ancestor", theirs, merged, check=False).returncode == 0, "keeps the GitHub commit")

    # After the merge CNB is ahead of GitHub (the reverse direction pushes it
    # back), so a re-run must report "ahead" and create no further commit.
    r = run("to-cnb", work, cnb, gh)
    check(r.returncode == 0 and "ahead" in r.stdout, f"converges: re-run pulls nothing\n{r.stdout}")
    check(head(cnb, "refs/heads/main") == merged, "and pushes nothing")


def test_conflict(root: str) -> None:
    print("conflict: both sides edited the same line")
    cnb, gh, work = setup(root)
    other = os.path.join(root, "other")
    git(root, "clone", "-q", gh, other)
    git(other, "checkout", "-q", "main")
    commit(other, "a.txt", "github wins\n", "gh: rewrite a")
    git(other, "push", "-q", "origin", "main")

    commit(work, "a.txt", "cnb wins\n", "cnb: rewrite a")
    git(work, "push", "-q", "origin", "main")
    before = head(cnb, "refs/heads/main")

    r = run("to-cnb", work, cnb, gh)
    check(r.returncode == 3, f"exits 3 on conflict (got {r.returncode})")
    check("a.txt" in r.stderr, "names the conflicted file")
    check(head(cnb, "refs/heads/main") == before, "CNB main is untouched")
    check(os.path.exists(os.path.join(work, ".git", "MERGE_HEAD")) is False, "no merge left in progress")


def test_tags(root: str) -> None:
    print("tags: GitHub -> CNB, GitHub's own tags never rewritten")
    cnb, gh, work = setup(root)
    git(work, "tag", "v1.0.0")
    git(work, "push", "-q", "origin", "refs/tags/v1.0.0")
    check(git(gh, "tag", "-l").stdout.strip() == "", "GitHub has no tag yet")

    # to-github runs where origin IS GitHub (that is how GitHub Actions checks
    # out), so drive it from a clone of the GitHub remote.
    other = os.path.join(root, "other")
    if not os.path.isdir(other):
        git(root, "clone", "-q", gh, other)

    # CNB has v1.0.0 and GitHub does not -> it is pushed.
    r = run("to-github", other, cnb, gh)
    check(r.returncode == 0, f"exit 0 (got {r.returncode})\n{r.stderr}")
    check(git(gh, "rev-parse", "refs/tags/v1.0.0").stdout.strip() == head(work), "tag arrived on GitHub")

    # to-cnb: GitHub has v1.1.0 only -> it is pushed to CNB.
    git(other, "checkout", "-q", "main")
    commit(other, "c.txt", "c\n", "gh: c")
    git(other, "push", "-q", "origin", "main")
    git(other, "tag", "v1.1.0")
    git(other, "push", "-q", "origin", "refs/tags/v1.1.0")

    r = run("to-cnb", work, cnb, gh)
    check(r.returncode == 0, f"exit 0 (got {r.returncode})\n{r.stderr}")
    check(git(cnb, "rev-parse", "refs/tags/v1.1.0").stdout.strip() == head(other), "v1.1.0 mirrored to CNB")

    # A CNB tag at a different commit must not overwrite GitHub's. Point it at
    # the seed commit, which both sides still have and which is not v1.1.0.
    git(cnb, "update-ref", "refs/tags/v1.1.0", head(other, "HEAD~1"))
    gh_tag = git(gh, "rev-parse", "refs/tags/v1.1.0").stdout.strip()
    r = run("to-github", other, cnb, gh)
    check(r.returncode == 0, f"exit 0 (got {r.returncode})\n{r.stderr}")
    check(git(gh, "rev-parse", "refs/tags/v1.1.0").stdout.strip() == gh_tag, "GitHub tag left alone")
    check("left alone" in r.stdout or "already has" in r.stdout, f"and reported\n{r.stdout}")


def test_both(root: str) -> None:
    print("both: one run carries both sides' work across, in either order")
    cnb, gh, work = setup(root)
    other = os.path.join(root, "other")
    git(root, "clone", "-q", gh, other)
    git(other, "checkout", "-q", "main")

    # GitHub moves...
    theirs = commit(other, "from-gh.txt", "gh\n", "gh: file")
    git(other, "push", "-q", "origin", "main")
    # ...and so does CNB, on a different file.
    ours = commit(work, "from-cnb.txt", "cnb\n", "cnb: file")
    git(work, "push", "-q", "origin", "main")

    r = run("both", work, cnb, gh)
    check(r.returncode == 0, f"exit 0 (got {r.returncode})\n{r.stderr}")
    merged = head(cnb, "refs/heads/main")
    check(merged not in (ours, theirs), "CNB got a merge commit")
    check(head(gh, "refs/heads/main") == merged, "and GitHub was pushed the same commit")
    check(git(gh, "merge-base", "--is-ancestor", theirs, merged, check=False).returncode == 0, "GitHub keeps its own commit")
    check(git(gh, "merge-base", "--is-ancestor", ours, merged, check=False).returncode == 0, "GitHub receives the CNB commit")

    r = run("both", work, cnb, gh)
    check(r.returncode == 0, f"re-run exits 0 (got {r.returncode})\n{r.stderr}")
    check(head(cnb, "refs/heads/main") == merged and head(gh, "refs/heads/main") == merged,
          f"second run changes nothing on either side\n{r.stdout}")

    # GitHub-only commit, nothing new on CNB: the pull fast-forwards and the
    # push half must recognise there is nothing left to send.
    git(other, "fetch", "-q", "origin")
    git(other, "reset", "-q", "--hard", "origin/main")
    later = commit(other, "later.txt", "later\n", "gh: later")
    git(other, "push", "-q", "origin", "main")
    r = run("both", work, cnb, gh)
    check(r.returncode == 0, f"exit 0 (got {r.returncode})\n{r.stderr}")
    check(head(cnb, "refs/heads/main") == later, "CNB fast-forwarded to the GitHub commit")
    check("already has" in r.stdout, f"push half reports nothing to send\n{r.stdout}")


def test_pipeline_stages(root: str) -> None:
    """The two commands `.cnb.yml` runs, in the order it runs them."""
    print("sync job: pull -> push, as two stages")
    cnb, gh, work = setup(root)
    other = os.path.join(root, "other")
    git(root, "clone", "-q", gh, other)
    git(other, "checkout", "-q", "main")
    theirs = commit(other, "gh.txt", "gh\n", "gh: file")
    git(other, "push", "-q", "origin", "main")
    ours = commit(work, "cnb.txt", "cnb\n", "cnb: file")
    git(work, "push", "-q", "origin", "main")

    r = run("to-cnb", work, cnb, gh)
    check(r.returncode == 0, f"pull stage exit 0 (got {r.returncode})\n{r.stderr}")
    r = run("to-github", work, cnb, gh)
    check(r.returncode == 0, f"push stage exit 0 (got {r.returncode})\n{r.stderr}")

    merged = head(cnb, "refs/heads/main")
    check(head(gh, "refs/heads/main") == merged, "both sides end up on the same commit")
    check(git(gh, "merge-base", "--is-ancestor", theirs, merged, check=False).returncode == 0, "GitHub's commit survived")
    check(git(gh, "merge-base", "--is-ancestor", ours, merged, check=False).returncode == 0, "CNB's commit arrived")


def test_token_required(root: str) -> None:
    print("to-github: a github.com push without a token fails with a usable message")
    cnb, gh, work = setup(root)
    # Point the GitHub URL at the real host so the script treats it as remote.
    # Nothing is pushed: the token check runs first and exits before any fetch.
    r = run("to-github", work, cnb, "https://github.com/yiqiui/PinSight.git")
    check(r.returncode == 4, f"exits 4 (got {r.returncode})\n{r.stderr}")
    check("GITHUB_SYNC_TOKEN" in r.stderr, f"names the variable to set\n{r.stderr}")
    check("ghp_" not in r.stdout + r.stderr, "prints no credential")


def test_release_one_way(root: str) -> None:
    """Code both ways; Releases GitHub -> CNB only, never back from CNB.

    The six platform packages are built by GitHub's release.yml. The mirror
    copies their notes + assets into a CNB Release in the to-cnb half, but the
    to-github half carries source and tags only - so there is no "which side
    wins" question for Releases. The script must still contain the mirror code
    and the --no-releases switch that lets the pull and Release stages be
    separate.
    """
    print("releases: mirrored GitHub -> CNB, never pushed back")
    code = open(SCRIPT).read()
    for needed in ("mirror_releases", "upload_asset", "/-/releases", "api.github.com", "--no-releases"):
        check(needed in code, f"sync_mirror.py still has {needed}")
    # to-github must not call the Release mirror: it only pushes code + tags.
    i = code.index("def sync_to_github")
    j = code.index("def main", i)
    check("mirror_releases" not in code[i:j], "to-github never mirrors Releases back")

    cnb_yml = open(os.path.join(HERE, "..", ".cnb.yml")).read()
    check("mirror GitHub Releases into CNB" in cnb_yml, "the pipeline has the one-way Release stage")
    pull = cnb_yml.index("pull GitHub main and tags into CNB")
    rel = cnb_yml.index("mirror GitHub Releases into CNB")
    push = cnb_yml.index("push CNB main and tags to GitHub")
    check(pull < rel < push, "stages run pull -> Releases -> push")


def test_github_api_auth(root: str) -> None:
    """The Release mirror must not go out anonymous once a token exists.

    Anonymous api.github.com is 60 calls an hour per runner IP, shared by every
    build on that host; that is how CNB's Releases silently drifted while the
    mirror stage kept exiting 0.
    """
    print("github api: authenticated when a token is set, anonymous only without one")
    snippet = (
        "import importlib.util, sys;"
        "s = importlib.util.spec_from_file_location('m', sys.argv[1]);"
        "m = importlib.util.module_from_spec(s); s.loader.exec_module(m);"
        "print(m.github_headers().get('Authorization', ''))"
    )

    def headers(token: str) -> str:
        env = {k: v for k, v in os.environ.items() if k not in ("GITHUB_SYNC_TOKEN", "GH_TOKEN")}
        env["PINSIGHT_GITHUB_URL"] = "https://github.com/yiqiui/PinSight.git"
        if token:
            env["GITHUB_SYNC_TOKEN"] = token
        proc = subprocess.run([sys.executable, "-c", snippet, SCRIPT], capture_output=True, text=True, env=env)
        if proc.returncode != 0:
            raise AssertionError(proc.stderr)
        return proc.stdout.strip()

    check(headers("github_pat_test") == "Bearer github_pat_test", "sends the token as a bearer")
    check(headers("") == "", "and sends no Authorization header without one")


def test_no_timer(root: str) -> None:
    """Both directions fire on the commit itself - nothing polls.

    The old `crontab:` block was the only thing that ran on a clock; a push to
    CNB is the `push` block, a push to GitHub is the OPENAPI trigger that
    ci.yml's notify-cnb job calls. If a cron ever comes back, this catches it.
    """
    print("no timer: sync is triggered by push on both sides")
    cnb_yml = open(os.path.join(HERE, "..", ".cnb.yml")).read()
    ci_yml = open(os.path.join(HERE, "..", ".github", "workflows", "ci.yml")).read()
    check("crontab" not in cnb_yml, ".cnb.yml has no crontab block")
    check("api_trigger_sync" in cnb_yml, ".cnb.yml handles the api_trigger_sync event")
    check("crontab" not in ci_yml and "schedule:" not in ci_yml, "ci.yml has no scheduled workflow")
    check("build/start" in ci_yml, "ci.yml calls the OPENAPI build/start endpoint")
    check("api_trigger_sync" in ci_yml, "with the event name .cnb.yml listens for")
    # Whatever the nudge needs is a hard failure now: no cron catches up later.
    check("::error::" in ci_yml, "a refused or missing-token trigger fails the job")
    check("hourly cron" not in ci_yml, "and nothing in ci.yml promises a cron fallback")


def test_secret_file_format(root: str) -> None:
    """The file `.cnb.yml` imports must be flat, unique-key YAML.

    The push stage's `imports` is parsed by the platform before any script
    runs - a duplicate key there (the usual way to break it is to paste
    `allow_slugs` twice) fails the stage with `Failed to parse file: ...,
    duplicated mapping key (4:1)` and no log of the actual push. That reads
    like a broken pipeline when the fix is one line in the secret repository.
    This test pins the shape the README tells you to write, and the message
    below is the one to look for when that stage dies before its script.
    """
    print("secret file: flat yaml, one key each, no duplicate keys")
    readme = open(os.path.join(HERE, "..", "README.md")).read()
    block = readme.split("file github-sync.yml", 1)[1].split("```", 1)[0]
    lines = [l for l in block.splitlines() if l.strip() and not l.lstrip().startswith("#")]
    keys = [l.split(":", 1)[0].strip() for l in lines]
    check("GITHUB_SYNC_TOKEN" in keys, "README's secret file block sets GITHUB_SYNC_TOKEN")
    check(len(keys) == len(set(keys)), f"no duplicate key in the documented block ({keys})")
    check(all(k for k in keys), "every documented line is a `key: value` pair")

    cnb_yml = open(os.path.join(HERE, "..", ".cnb.yml")).read()
    # Two stages import the secret: the Release mirror (GitHub API quota) and
    # the push (write access). Neither is the pull: a broken secret file must
    # not take the code pull down with it.
    check(cnb_yml.count("pinsight-secrets") == 2, "the secret is imported by the Release and push stages")
    pull = cnb_yml.index("pull GitHub main and tags into CNB")
    first = cnb_yml.index("pinsight-secrets")
    second = cnb_yml.index("pinsight-secrets", first + 1)
    check(first > pull and second > pull, "and never by the pull stage")


def main() -> int:
    for fn in (test_fast_forward, test_merge, test_conflict, test_tags, test_both,
               test_pipeline_stages, test_token_required, test_release_one_way,
               test_github_api_auth, test_no_timer, test_secret_file_format):
        with tempfile.TemporaryDirectory(prefix="pinsight-sync-") as root:
            fn(root)
    print("\nall sync tests passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
