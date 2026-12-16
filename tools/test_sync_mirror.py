#!/usr/bin/env python3
"""Exercise tools/sync_mirror.py's git half against throwaway local repos.

The release mirror talks to the CNB API and is not covered here; everything
that decides *what* gets pushed is. Run with:  python3 tools/test_sync_mirror.py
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
    """The three commands `.cnb.yml` runs, in the order it runs them."""
    print("sync job: pull -> Releases -> push, as three stages")
    cnb, gh, work = setup(root)
    other = os.path.join(root, "other")
    git(root, "clone", "-q", gh, other)
    git(other, "checkout", "-q", "main")
    theirs = commit(other, "gh.txt", "gh\n", "gh: file")
    git(other, "push", "-q", "origin", "main")
    ours = commit(work, "cnb.txt", "cnb\n", "cnb: file")
    git(work, "push", "-q", "origin", "main")

    r = run("to-cnb", work, cnb, gh, "--no-releases")
    check(r.returncode == 0, f"pull stage exit 0 (got {r.returncode})\n{r.stderr}")
    r = run("to-cnb", work, cnb, gh, "--no-code")
    check(r.returncode == 0, f"release stage exit 0 (got {r.returncode})\n{r.stderr}")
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


def test_github_api_auth(root: str) -> None:
    """The Release mirror must not go out anonymous once a token exists.

    Anonymous api.github.com is 60 calls an hour per runner IP, shared by every
    build on that host; that is how CNB's v0.1.4 assets stayed different from
    GitHub's while the mirror stage kept exiting 0.
    """
    print("github api: authenticated when a token is set, anonymous only without one")
    code = (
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
        proc = subprocess.run([sys.executable, "-c", code, SCRIPT], capture_output=True, text=True, env=env)
        if proc.returncode != 0:
            raise AssertionError(proc.stderr)
        return proc.stdout.strip()

    check(headers("github_pat_test") == "Bearer github_pat_test", "sends the token as a bearer")
    check(headers("") == "", "and sends no Authorization header without one")


def main() -> int:
    for fn in (test_fast_forward, test_merge, test_conflict, test_tags, test_both,
               test_pipeline_stages, test_token_required, test_github_api_auth):
        with tempfile.TemporaryDirectory(prefix="pinsight-sync-") as root:
            fn(root)
    print("\nall sync tests passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
