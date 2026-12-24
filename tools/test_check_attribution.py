#!/usr/bin/env python3
"""Self-test for tools/check_attribution.py using throwaway local repos."""

from __future__ import annotations

import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPT = os.path.join(HERE, "check_attribution.py")
SAFE_IDENTITY = {
    "GIT_AUTHOR_NAME": "t",
    "GIT_AUTHOR_EMAIL": "t@example.invalid",
    "GIT_COMMITTER_NAME": "t",
    "GIT_COMMITTER_EMAIL": "t@example.invalid",
}


def git(cwd: str, *args: str, env: dict[str, str] | None = None) -> subprocess.CompletedProcess:
    run_env = dict(os.environ)
    run_env.update(SAFE_IDENTITY)
    if env:
        run_env.update(env)
    proc = subprocess.run(
        ["git", "-c", "commit.gpgsign=false", *args],
        cwd=cwd,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        env=run_env,
    )
    if proc.returncode != 0:
        raise AssertionError(f"git {' '.join(args)} -> {proc.returncode}\n{proc.stderr}")
    return proc


def init_repo(root: str) -> str:
    work = os.path.join(root, "work")
    git(root, "init", "-q", "-b", "main", work)
    return work


def commit(
    work: str,
    subject: str,
    body: str = "",
    *,
    env: dict[str, str] | None = None,
) -> str:
    args = ["commit", "-q", "--allow-empty", "-m", subject]
    if body:
        args += ["-m", body]
    git(work, *args, env=env)
    return git(work, "rev-parse", "HEAD").stdout.strip()


def guard(work: str, *args: str, env: dict[str, str] | None = None) -> subprocess.CompletedProcess:
    run_env = {k: v for k, v in os.environ.items() if not k.startswith("CNB_")}
    run_env.update(SAFE_IDENTITY)
    if env:
        run_env.update(env)
    return subprocess.run(
        [sys.executable, SCRIPT, *args],
        cwd=work,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        env=run_env,
    )


def expect_pass(proc: subprocess.CompletedProcess, label: str) -> None:
    if proc.returncode != 0:
        raise AssertionError(f"{label}: expected pass, got {proc.returncode}\n{proc.stdout}\n{proc.stderr}")


def expect_fail(proc: subprocess.CompletedProcess, label: str, contains: str = "") -> str:
    if proc.returncode == 0:
        raise AssertionError(f"{label}: expected failure, but guard passed\n{proc.stdout}")
    if contains and contains not in proc.stderr:
        raise AssertionError(
            f"{label}: expected {contains!r} in stderr, got:\n{proc.stderr}"
        )
    return proc.stderr


def test_clean_and_product_mentions() -> None:
    with tempfile.TemporaryDirectory() as tmp:
        work = init_repo(tmp)
        sha = commit(
            work,
            "feat(ai): support Claude/Gemini/OpenAI/DeepSeek wire protocols",
            "Documentation only: the Claude API, Gemini API and OpenAI API stay supported.",
        )
        expect_pass(guard(work, "--rev", sha), "product mentions")

        clean = commit(
            work,
            "fix: keep tray tooltip stable",
            "Co-authored-by: Alice <alice@example.com>",
        )
        expect_pass(guard(work, "--range", f"{sha}..{clean}"), "human co-author")


def test_ai_attribution_fails() -> None:
    bad_trailers = [
        "Co-Authored-By: Claude Opus 4.6 <noreply@anthropic.com>",
        "Co-Authored-By: WorkBuddy AI <noreply@workbuddy.ai>",
        "Co-Authored-By: WorkBuddyCode <noreply@cnb.cool>",
        "Co-Authored-By: Cursor Agent <cursoragent@cursor.com>",
        "Signed-off-by: GitHub Copilot <copilot@github.com>",
        "Helped-by: AI Assistant <assistant@example.invalid>",
    ]
    with tempfile.TemporaryDirectory() as tmp:
        work = init_repo(tmp)
        for trailer in bad_trailers:
            sha = commit(work, "chore: test trailer", trailer)
            err = expect_fail(guard(work, "--rev", sha), trailer)
            assert "AI attribution trailer" in err, err

        commit(work, "feat: ai author", env={
            "GIT_AUTHOR_NAME": "Claude",
            "GIT_AUTHOR_EMAIL": "noreply@anthropic.com",
        })
        expect_fail(
            guard(work, "--rev", "HEAD"),
            "AI author",
            contains="author identity",
        )

        commit(work, "feat: ai committer", env={
            "GIT_COMMITTER_NAME": "WorkBuddy AI",
            "GIT_COMMITTER_EMAIL": "noreply@workbuddy.ai",
        })
        expect_fail(
            guard(work, "--rev", "HEAD"),
            "AI committer",
            contains="committer identity",
        )


def test_cnb_automation_allowed() -> None:
    with tempfile.TemporaryDirectory() as tmp:
        work = init_repo(tmp)
        commit(
            work,
            "sync: merge cnb main",
            env={
                "GIT_AUTHOR_NAME": "临时免费，节后再说",
                "GIT_AUTHOR_EMAIL": "RMUtwfRkVTPEjtDqUaWVZC+yiqiui@noreply.cnb.cool",
                "GIT_COMMITTER_NAME": "cnb",
                "GIT_COMMITTER_EMAIL": "cnb@cnb.local",
            },
        )
        expect_pass(guard(work, "--rev", "HEAD"), "cnb sync identity")


def test_range_ignores_existing_history() -> None:
    with tempfile.TemporaryDirectory() as tmp:
        work = init_repo(tmp)
        seed = commit(work, "chore: seed repository")
        old = commit(
            work,
            "docs: old commit",
            "Co-Authored-By: WorkBuddy AI <noreply@workbuddy.ai>",
        )
        new = commit(work, "fix: clean future commit")
        expect_fail(
            guard(work, "--rev", old),
            "old trailer directly",
            contains="AI attribution trailer",
        )
        expect_pass(guard(work, "--range", f"{old}..{new}"), "new commit range")
        expect_fail(
            guard(work, "--range", f"{seed}..{new}"),
            "range containing old trailer",
            contains="AI attribution trailer",
        )


def test_message_file_checks_message_and_identities() -> None:
    with tempfile.TemporaryDirectory() as tmp:
        work = init_repo(tmp)
        msg = os.path.join(tmp, "COMMIT_EDITMSG")
        with open(msg, "w", encoding="utf-8") as fh:
            fh.write("fix: clean\n\nCo-authored-by: Claude <noreply@anthropic.com>\n")
        expect_fail(guard(work, "--message-file", msg), "message-file trailer")

        with open(msg, "w", encoding="utf-8") as fh:
            fh.write("feat: support Claude API docs\n")
        expect_pass(guard(work, "--message-file", msg), "message-file clean")
        expect_fail(
            guard(
                work,
                "--message-file",
                msg,
                env={
                    "GIT_AUTHOR_NAME": "Claude",
                    "GIT_AUTHOR_EMAIL": "noreply@anthropic.com",
                },
            ),
            "message-file AI author env",
        )


def test_ci_env_ranges() -> None:
    with tempfile.TemporaryDirectory() as tmp:
        work = init_repo(tmp)
        old = commit(work, "docs: old", "Co-Authored-By: WorkBuddy AI <noreply@workbuddy.ai>")
        new = commit(work, "fix: new\n\nnot an attribution line")
        expect_pass(
            guard(
                work,
                "--ci",
                env={
                    "CNB_EVENT": "push",
                    "CNB_BEFORE_SHA": old,
                    "CNB_COMMIT": new,
                },
            ),
            "cnb push range",
        )
        expect_fail(
            guard(
                work,
                "--ci",
                env={
                    "CNB_EVENT": "push",
                    "CNB_BEFORE_SHA": "0" * 40,
                    "CNB_COMMIT": old,
                },
            ),
            "cnb new-branch tip",
            contains="AI attribution trailer",
        )

        base = new
        bad = commit(work, "feat: bad", "Co-Authored-By: Claude <noreply@anthropic.com>")
        expect_fail(
            guard(
                work,
                "--ci",
                env={
                    "CNB_PULL_REQUEST": "true",
                    "CNB_PULL_REQUEST_TARGET_SHA": base,
                    "CNB_PULL_REQUEST_SHA": bad,
                },
            ),
            "cnb PR range",
            contains="AI attribution trailer",
        )


def main() -> int:
    tests = [
        test_clean_and_product_mentions,
        test_ai_attribution_fails,
        test_cnb_automation_allowed,
        test_range_ignores_existing_history,
        test_message_file_checks_message_and_identities,
        test_ci_env_ranges,
    ]
    for test in tests:
        test()
        print(f"ok {test.__name__}")
    print(f"all {len(tests)} attribution guard tests passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
