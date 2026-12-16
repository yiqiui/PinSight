#!/usr/bin/env python3
"""Keep cnb.cool/yiqiui/PinSight and github.com/yiqiui/PinSight identical.

Each direction is driven from the platform that is allowed to write, so no
long-lived credential has to be copied to the other side:

  --direction to-cnb     runs in the CNB pipeline (push / crontab / button)
      pulls GitHub's main + tags anonymously, makes CNB main match, then
      mirrors GitHub Releases - notes and every asset - into CNB Releases.

  --direction to-github  runs in GitHub Actions (schedule / manual)
      pulls CNB's main + tags anonymously and pushes them to GitHub with the
      workflow's own GITHUB_TOKEN. A tag GitHub already has is reported, never
      rewritten: the release assets there were built from that commit.

GitHub is the source of truth for tags and Releases - `.github/workflows/
release.yml` builds the six platform packages there, so CNB mirrors them
instead of competing. Code flows both ways: whichever side is ahead wins, and
when both moved the scripts merge (never force-push) so repeated runs converge
and can never oscillate.

Needs git + python3 (stdlib only). `to-cnb` also reads CNB_TOKEN,
CNB_API_ENDPOINT and CNB_REPO_SLUG, which every CNB pipeline injects.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request

GITHUB_SLUG = os.environ.get("PINSIGHT_GITHUB_SLUG", "yiqiui/PinSight")
CNB_SLUG = os.environ.get("PINSIGHT_CNB_SLUG") or os.environ.get("CNB_REPO_SLUG", "yiqiui/PinSight")
# The URLs are derived from the slugs so a fork only has to set those two.
# Both can be overridden outright, which is how the merge paths are tested
# against throwaway local repos (see tools/test_sync_mirror.py).
GITHUB_URL = os.environ.get("PINSIGHT_GITHUB_URL") or f"https://github.com/{GITHUB_SLUG}.git"
CNB_URL = os.environ.get("PINSIGHT_CNB_URL") or f"https://cnb.cool/{CNB_SLUG}.git"
API = os.environ.get("CNB_API_ENDPOINT", "https://api.cnb.cool").rstrip("/")
TOKEN = os.environ.get("CNB_TOKEN", "")

CHUNK = 1 << 20
IDENTITY = ("PinSight Sync", "sync@pinsight.invalid")


def log(msg: str) -> None:
    print(f"[mirror] {msg}", flush=True)


def fail(msg: str, code: int = 1):
    print(f"[mirror] ERROR: {msg}", file=sys.stderr, flush=True)
    raise SystemExit(code)


def git(*args: str, check: bool = True) -> subprocess.CompletedProcess:
    proc = subprocess.run(["git", *args], capture_output=True, text=True)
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


def fetch_remote(name: str, url: str, tag_dest: str) -> None:
    """Fetch `main` and every tag from the other side (anonymous, read-only).

    `tag_dest` keeps the other side's tags out of refs/tags/*, so a CNB tag can
    never clobber the local tag of the same name that we may have to push.
    """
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
    """Move local main onto `source`'s main (fast-forward, else merge)."""
    ensure_on_main()
    local = git_out("rev-parse", "refs/heads/main")
    remote = git_out("rev-parse", f"refs/remotes/{source}/main")

    if local == remote:
        log(f"main: identical ({local[:8]})")
        return "identical"
    if is_ancestor(remote, local):
        ahead = git_out("rev-list", "--count", f"{remote}..{local}")
        log(f"main: local is {ahead} commit(s) ahead of {source} - nothing to pull")
        return "ahead"
    if is_ancestor(local, remote):
        log(f"main: fast-forward to {source} {remote[:8]}")
        if dry_run:
            return "fast-forward"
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

    if dry_run:
        return "merge"

    push = git("push", push_remote, "refs/heads/main:refs/heads/main", check=False)
    if push.returncode != 0:
        fail(f"push of main to {push_remote} failed: {push.stderr.strip()}")
    log(f"main: pushed to {push_remote} ({git_out('rev-parse', 'refs/heads/main')[:8]})")
    return "pushed"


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


# --------------------------------------------------------------------------
# Release mirror (GitHub -> CNB)
# --------------------------------------------------------------------------


def cnb_api(method: str, path: str, body=None, raw_url: str | None = None, ok=(200, 201, 204)):
    url = raw_url or f"{API}/{CNB_SLUG}{path}"
    headers = {"Authorization": f"Bearer {TOKEN}", "Accept": "application/vnd.cnb.api+json"}
    data = None
    if body is not None:
        data = json.dumps(body).encode()
        headers["Content-Type"] = "application/json"
    req = urllib.request.Request(url, data=data, headers=headers, method=method)
    try:
        with urllib.request.urlopen(req, timeout=120) as resp:
            status, payload = resp.status, resp.read()
    except urllib.error.HTTPError as err:
        status, payload = err.code, err.read()
    except urllib.error.URLError as err:
        fail(f"CNB API {method} {url} unreachable: {err.reason}")
    if status not in ok:
        fail(f"CNB API {method} {url} -> {status}: {payload[:300].decode(errors='replace')}")
    if not payload:
        return None
    try:
        return json.loads(payload)
    except json.JSONDecodeError:
        return payload.decode(errors="replace")


def cnb_releases() -> dict:
    """tag_name -> release, following the platform's 50-per-page paging."""
    out, page = {}, 1
    while True:
        batch = cnb_api("GET", f"/-/releases?page={page}&page_size=50") or []
        for rel in batch:
            out[rel["tag_name"]] = rel
        if len(batch) < 50:
            return out
        page += 1


def github_json(path: str):
    req = urllib.request.Request(
        f"https://api.github.com/repos/{GITHUB_SLUG}{path}",
        headers={"Accept": "application/vnd.github+json", "User-Agent": "pinsight-mirror"},
    )
    with urllib.request.urlopen(req, timeout=60) as resp:
        return json.load(resp)


def github_releases():
    """Published releases (oldest first) plus the tag GitHub calls latest.

    `latest` is returned as None when the API call that answers it fails, and
    the caller then leaves CNB's own `is_latest` alone: clearing it because a
    rate-limited request could not be made would be worse than being one run
    late.
    """
    try:
        rels = github_json("/releases?per_page=100")
    except urllib.error.HTTPError as err:
        if err.code in (403, 429):
            log("releases: GitHub API rate limits this runner IP - retry on the next run")
            return None
        fail(f"GitHub releases list failed: {err}")
    except urllib.error.URLError as err:
        log(f"releases: GitHub unreachable ({err.reason}) - retry on the next run")
        return None
    try:
        latest = github_json("/releases/latest").get("tag_name")
    except Exception:
        latest = None
    published = sorted((r for r in rels if not r.get("draft")), key=lambda r: r.get("published_at") or "")
    return published, latest


def download(url: str, dest: str, expect_size: int) -> str:
    """Download to dest; returns the sha256 hex digest."""
    digest, written = hashlib.sha256(), 0
    req = urllib.request.Request(url, headers={"User-Agent": "pinsight-mirror"})
    with urllib.request.urlopen(req, timeout=600) as resp, open(dest, "wb") as out:
        while True:
            chunk = resp.read(CHUNK)
            if not chunk:
                break
            out.write(chunk)
            digest.update(chunk)
            written += len(chunk)
    if written != expect_size:
        fail(f"{os.path.basename(dest)}: downloaded {written} bytes, GitHub reports {expect_size}")
    return digest.hexdigest()


def upload_asset(release_id: str, name: str, path: str, size: int) -> None:
    """CNB's three-step asset upload: ticket -> PUT -> confirm."""
    ticket = cnb_api(
        "POST",
        f"/-/releases/{release_id}/asset-upload-url",
        {"asset_name": name, "size": size, "overwrite": True, "ttl": 0},
    )
    with open(path, "rb") as fh:
        body = fh.read()
    put = urllib.request.Request(ticket["upload_url"], data=body, method="PUT")
    try:
        with urllib.request.urlopen(put, timeout=900) as resp:
            if resp.status not in (200, 201, 204):
                fail(f"upload of {name} returned {resp.status}")
    except urllib.error.HTTPError as err:
        fail(f"upload of {name} failed: {err.code} {err.read()[:200].decode(errors='replace')}")
    cnb_api("POST", "", raw_url=ticket["verify_url"])


def mirror_releases(dry_run: bool) -> None:
    if not TOKEN:
        fail("CNB_TOKEN is empty - the release mirror needs it")
    listed = github_releases()
    if not listed:
        return
    published, latest = listed
    if not published:
        log("releases: GitHub has none yet")
        return

    tags, have = refs_under("gh-tags"), cnb_releases()
    for rel in published:
        tag = rel["tag_name"]
        sha = tags.get(tag)
        if not sha:
            log(f"releases: {tag} has no tag on CNB yet (code sync brings it) - skipped")
            continue
        wanted = {
            "name": rel.get("name") or tag,
            "body": rel.get("body") or "",
            "prerelease": bool(rel.get("prerelease")),
        }
        # Unknown latest (API hiccup) means "do not touch this flag".
        want_latest = None if latest is None else (tag == latest)
        existing = have.get(tag)
        if existing is None:
            log(f"releases: {tag} missing on CNB -> create")
            if not dry_run:
                payload = {"tag_name": tag, "target_commitish": sha, "draft": False, **wanted}
                if want_latest is not None:
                    payload["make_latest"] = "true" if want_latest else "false"
                existing = cnb_api("POST", "/-/releases", payload)
        else:
            changed = {k: v for k, v in wanted.items() if existing.get(k) != v}
            if want_latest is not None and bool(existing.get("is_latest")) != want_latest:
                changed["make_latest"] = "true" if want_latest else "false"
            if changed:
                log(f"releases: {tag} metadata differs ({', '.join(sorted(changed))}) -> patch")
                if not dry_run:
                    cnb_api("PATCH", f"/-/releases/{existing['id']}", changed)
                    existing = cnb_api("GET", f"/-/releases/tags/{tag}")
        if existing is None:
            for asset in rel.get("assets", []):
                log(f"releases: {tag}/{asset['name']} would be uploaded ({asset['size']} bytes)")
            continue

        present = {a["name"]: a for a in (existing.get("assets") or [])}
        for asset in rel.get("assets", []):
            name, size = asset["name"], asset["size"]
            gh_digest = (asset.get("digest") or "").split(":")[-1] or None
            cur = present.get(name)
            if cur and cur.get("size") == size and (gh_digest is None or cur.get("hash_value") == gh_digest):
                continue
            if dry_run:
                log(f"releases: {tag}/{name} would be uploaded ({size} bytes)")
                continue
            tmpdir = tempfile.mkdtemp(prefix="pinsight-asset-")
            try:
                dest = os.path.join(tmpdir, name)
                log(f"releases: {tag}/{name} <- GitHub ({size} bytes)")
                digest = download(asset["browser_download_url"], dest, size)
                if gh_digest and digest != gh_digest:
                    fail(f"{name}: sha256 {digest} != GitHub's {gh_digest}")
                upload_asset(existing["id"], name, dest, size)
            finally:
                shutil.rmtree(tmpdir, ignore_errors=True)
        log(f"releases: {tag} mirrored ({len(rel.get('assets', []))} asset(s))")


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--direction", choices=["to-cnb", "to-github"], required=True)
    ap.add_argument("--dry-run", action="store_true", help="report what would change, change nothing")
    ap.add_argument("--no-code", action="store_true", help="skip branches and tags")
    ap.add_argument("--no-releases", action="store_true", help="skip the Release mirror")
    args = ap.parse_args()

    started = time.time()
    if args.direction == "to-cnb":
        fetch_remote("pinsight-github", GITHUB_URL, "gh-tags")
        if not args.no_code:
            sync_main("pinsight-github", "origin", args.dry_run)
            sync_tags("to-cnb", "origin", args.dry_run)
        if not args.no_releases:
            mirror_releases(args.dry_run)
    else:
        fetch_remote("pinsight-cnb", CNB_URL, "cnb-tags")
        if not args.no_code:
            sync_main("pinsight-cnb", "origin", args.dry_run)
            sync_tags("to-github", "origin", args.dry_run)
    log(f"done in {time.time() - started:.1f}s")
    return 0


if __name__ == "__main__":
    sys.exit(main())
