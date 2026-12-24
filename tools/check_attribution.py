#!/usr/bin/env python3
"""Reject AI attribution in commit metadata and attribution trailers.

PinSight documents and supports AI products, so ordinary commit text may
mention Claude, Gemini, OpenAI, and similar names.  This guard only looks at
Git identity headers (author/committer) and attribution trailers such as
Co-Authored-By, where a name or email would turn into a listed contributor.

Usage:
  python tools/check_attribution.py --message-file .git/COMMIT_EDITMSG
  python tools/check_attribution.py --range BASE..HEAD
  python tools/check_attribution.py --rev HEAD
  python tools/check_attribution.py --ci

Exit status is non-zero when any checked commit attributes authorship to an AI
agent or bot.
"""

from __future__ import annotations

import argparse
import os
import re
import subprocess
import sys

# Identity fields and attribution trailer values only.  Keep these patterns
# specific enough that human names (for example "Devin" or "Cline") are not
# rejected unless paired with an AI marker or a known AI service domain.
AI_IDENTITY_PATTERNS: tuple[tuple[str, re.Pattern[str]], ...] = (
    (
        "Claude/Anthropic",
        re.compile(r"(?<![a-z0-9])(?:claude(?:code)?|anthropic)(?![a-z0-9])", re.I),
    ),
    (
        "WorkBuddy/CodeBuddy",
        re.compile(
            r"(?<![a-z0-9])(?:workbuddy(?:code)?|workbuddy[-_ ]?ai|codebuddy)(?![a-z0-9])",
            re.I,
        ),
    ),
    (
        "Cursor Agent",
        re.compile(
            r"(?<![a-z0-9])(?:cursoragent|cursor[-_ ]?agent|cursor[-_ ]?ai)(?![a-z0-9])"
            r"|@cursor\.com\b",
            re.I,
        ),
    ),
    (
        "OpenAI/Codex/ChatGPT/GPT",
        re.compile(
            r"(?<![a-z0-9])(?:openai|chatgpt|codex|gpt(?:-?\d+(?:\.\d+)?)?)(?![a-z0-9])",
            re.I,
        ),
    ),
    (
        "Gemini/Antigravity",
        re.compile(r"(?<![a-z0-9])(?:gemini|antigravity)(?![a-z0-9])", re.I),
    ),
    ("GitHub Copilot", re.compile(r"(?<![a-z0-9])copilot(?![a-z0-9])", re.I)),
    ("DeepSeek", re.compile(r"(?<![a-z0-9])deepseek(?![a-z0-9])", re.I)),
    ("Qwen", re.compile(r"(?<![a-z0-9])qwen(?![a-z0-9])", re.I)),
    (
        "Windsurf/Codeium",
        re.compile(r"(?<![a-z0-9])(?:windsurf|codeium)(?![a-z0-9])", re.I),
    ),
    (
        "AI coding agent",
        re.compile(
            r"(?<![a-z0-9])(?:aider|roocode|roo[-_ ]?code|tabnine|kiro|trae|"
            r"codewhisperer|openhands|swe[-_ ]?agent|opencode)(?![a-z0-9])",
            re.I,
        ),
    ),
    ("Amazon Q", re.compile(r"(?<![a-z0-9])amazon[-_ ]?q(?![a-z0-9])", re.I)),
    (
        "Cognition/Devin",
        re.compile(
            r"(?<![a-z0-9])cognition(?![a-z0-9])|@cognition\.(?:ai|com)\b"
            r"|(?<![a-z0-9])devin[-_ ]?(?:ai|agent)(?![a-z0-9])",
            re.I,
        ),
    ),
    (
        "Cline",
        re.compile(
            r"cline\.bot\b|(?<![a-z0-9])cline[-_ ]?(?:ai|agent)(?![a-z0-9])", re.I
        ),
    ),
    (
        "AI assistant/agent identity",
        re.compile(
            r"(?<![a-z0-9])ai(?:\s+(?:coding\s+)?"
            r"(?:assistant|agent|bot|coder|model|pair|programmer)"
            r"|[-_ ](?:assistant|agent|bot|coder)|"
            r"\s*(?:助手|智能体|代理|机器人))",
            re.I,
        ),
    ),
    ("LLM", re.compile(r"(?<![a-z0-9])(?:llm|large language model)(?![a-z0-9])", re.I)),
)

# Trailer keys that attribute a commit to a person (or tool).  Plain body lines
# and subject lines are intentionally not checked, so "support Claude API"
# remains valid.
ATTRIBUTION_TRAILER_KEYS = frozenset(
    {
        "co-authored-by",
        "co-committed-by",
        "authored-by",
        "committed-by",
        "signed-off-by",
        "reviewed-by",
        "acked-by",
        "tested-by",
        "reported-by",
        "suggested-by",
        "helped-by",
        "generated-by",
        "assisted-by",
        "written-by",
        "created-by",
        "crafted-by",
        "pair-programmed-with",
        "pair-programmed-by",
    }
)

TRAILER_RE = re.compile(r"^\s*([A-Za-z][A-Za-z0-9-]*)\s*:\s*(.*?)\s*$")
IDENT_RE = re.compile(r"^(.*?)\s*<([^<>]*)>\s+\d+\s+[+-]\d{4}$")


def find_ai_identity(text: str) -> tuple[str, str] | None:
    """Return (label, matched text) when *text* names an AI identity."""
    for label, pattern in AI_IDENTITY_PATTERNS:
        match = pattern.search(text)
        if match:
            return label, match.group(0)
    return None


def split_identity(ident: str) -> tuple[str, str]:
    match = IDENT_RE.match(ident.strip())
    if not match:
        return ident.strip(), ""
    return match.group(1).strip(), match.group(2).strip()


def identity_violation(role: str, ident: str) -> str | None:
    hit = find_ai_identity(ident)
    if not hit:
        return None
    label, matched = hit
    name, email = split_identity(ident)
    return (
        f"{role} identity {name!r} <{email}> looks like an AI contributor "
        f"(matched {label}: {matched!r})"
    )


def message_violations(message: str) -> list[str]:
    problems: list[str] = []
    for line_no, raw_line in enumerate(message.splitlines(), 1):
        line = raw_line.rstrip("\r")
        match = TRAILER_RE.match(line)
        if not match:
            continue
        key = match.group(1).lower().replace("_", "-")
        if key not in ATTRIBUTION_TRAILER_KEYS:
            continue
        value = match.group(2)
        hit = find_ai_identity(value)
        if hit:
            label, matched = hit
            problems.append(
                f"line {line_no}: AI attribution trailer is not allowed: "
                f"{line.strip()} (matched {label}: {matched!r})"
            )
    return problems


def check_commit(rev: str) -> list[str]:
    proc = subprocess.run(
        ["git", "cat-file", "commit", rev],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    if proc.returncode != 0:
        detail = proc.stderr.decode("utf-8", "replace").strip()
        return [f"{rev}: cannot read commit object: {detail}"]
    raw = proc.stdout
    headers, sep, body = raw.partition(b"\n\n")
    if not sep:
        return [f"{rev}: malformed commit object (no header/message separator)"]

    author = committer = ""
    for line in headers.split(b"\n"):
        if line.startswith(b"author "):
            author = line[len(b"author ") :].decode("utf-8", "replace")
        elif line.startswith(b"committer "):
            committer = line[len(b"committer ") :].decode("utf-8", "replace")

    message = body.decode("utf-8", "replace")
    problems: list[str] = []
    for role, ident in (("author", author), ("committer", committer)):
        if ident:
            problem = identity_violation(role, ident)
            if problem:
                problems.append(problem)
    for problem in message_violations(message):
        problems.append(f"message {problem}")
    return problems


def git_rev_list(spec: str) -> list[str]:
    proc = subprocess.run(
        ["git", "rev-list", spec],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    if proc.returncode != 0:
        raise SystemExit(
            f"attribution guard: git rev-list {spec!r} failed: {proc.stderr.strip()}"
        )
    return [line.strip() for line in proc.stdout.splitlines() if line.strip()]


def git_commit_exists(rev: str) -> bool:
    if not rev:
        return False
    proc = subprocess.run(
        ["git", "cat-file", "-e", f"{rev}^{{commit}}"],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    return proc.returncode == 0


def resolve_rev(rev: str) -> str:
    proc = subprocess.run(
        ["git", "rev-parse", "--verify", f"{rev}^{{commit}}"],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    if proc.returncode != 0:
        raise SystemExit(
            f"attribution guard: cannot resolve commit {rev!r}: {proc.stderr.strip()}"
        )
    return proc.stdout.strip()


def current_identities() -> list[tuple[str, str]]:
    result: list[tuple[str, str]] = []
    for role, var in (
        ("author", "GIT_AUTHOR_IDENT"),
        ("committer", "GIT_COMMITTER_IDENT"),
    ):
        proc = subprocess.run(
            ["git", "var", var],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            encoding="utf-8",
            errors="replace",
        )
        if proc.returncode != 0:
            raise SystemExit(
                f"attribution guard: cannot read {role} identity: {proc.stderr.strip()}"
            )
        result.append((role, proc.stdout.strip()))
    return result


def all_zero_sha(sha: str) -> bool:
    return bool(sha) and set(sha) == {"0"}


def ci_checks() -> list[tuple[str, str]]:
    """Decide what to check for the CNB CI environment.

    GitHub Actions passes an explicit --range/--rev, so this path is mainly for
    CNB.  It deliberately checks only newly introduced commits on normal pushes
    and PRs; existing historical trailers must not fail unrelated builds.
    """
    env = os.environ
    event = env.get("CNB_EVENT", "").lower()

    if env.get("CNB_PULL_REQUEST", "").lower() == "true":
        base = env.get("CNB_PULL_REQUEST_TARGET_SHA", "").strip()
        head = (
            env.get("CNB_PULL_REQUEST_SHA", "").strip()
            or env.get("CNB_COMMIT", "").strip()
            or "HEAD"
        )
        if base and not all_zero_sha(base) and git_commit_exists(base):
            if git_commit_exists(head):
                return [("range", f"{base}..{head}")]
        return [("rev", head)]

    if event in ("push", "commit.add"):
        before = env.get("CNB_BEFORE_SHA", "").strip()
        after = env.get("CNB_COMMIT", "").strip() or "HEAD"
        if (
            before
            and not all_zero_sha(before)
            and git_commit_exists(before)
            and git_commit_exists(after)
        ):
            return [("range", f"{before}..{after}")]
        return [("rev", after)]

    # Tag builds, manual triggers and sync triggers have no new commit range.
    return [("rev", env.get("CNB_COMMIT", "").strip() or "HEAD")]


def report(problems: list[str], prefix: str) -> int:
    if not problems:
        return 0
    for problem in problems:
        print(f"attribution guard: {prefix}{problem}", file=sys.stderr)
    print(
        "attribution guard: remove AI author/committer identities and AI "
        "Co-Authored-By / attribution trailers. Mentioning AI products in normal "
        "commit text or docs is fine.",
        file=sys.stderr,
    )
    return 1


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument(
        "--message-file",
        metavar="PATH",
        help="check one commit message file plus the current Git identities (commit-msg hook)",
    )
    group.add_argument(
        "--range",
        metavar="RANGE",
        help="check every commit selected by `git rev-list RANGE`",
    )
    group.add_argument("--rev", metavar="REV", help="check a single commit")
    group.add_argument(
        "--ci",
        action="store_true",
        help="derive the new-commit range from CNB environment variables",
    )
    args = parser.parse_args(argv)

    if args.message_file:
        try:
            with open(args.message_file, "r", encoding="utf-8", errors="replace") as fh:
                message = fh.read()
        except OSError as exc:
            raise SystemExit(f"attribution guard: cannot read message file: {exc}")
        problems = message_violations(message)
        for role, ident in current_identities():
            problem = identity_violation(role, ident)
            if problem:
                problems.append(problem)
        return report(problems, "commit message: ")

    checks: list[tuple[str, str]]
    if args.range:
        checks = [("range", args.range)]
    elif args.rev:
        checks = [("rev", args.rev)]
    else:
        checks = ci_checks()

    commits: list[str] = []
    for kind, spec in checks:
        if kind == "range":
            commits.extend(git_rev_list(spec))
        else:
            commits.append(resolve_rev(spec))

    # De-duplicate while preserving order (ranges can overlap if extended later).
    seen: set[str] = set()
    ordered = [sha for sha in commits if not (sha in seen or seen.add(sha))]

    all_problems: list[str] = []
    for sha in ordered:
        for problem in check_commit(sha):
            all_problems.append(f"{sha[:12]}: {problem}")

    if all_problems:
        return report(all_problems, "")
    if ordered:
        print(f"attribution guard: checked {len(ordered)} commit(s), all clean")
    else:
        print("attribution guard: no commits selected, nothing to check")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
