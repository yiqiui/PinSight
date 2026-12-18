#!/usr/bin/env python3
"""End-to-end smoke test for the PinSight binary.

`cargo test` covers the pure functions; this runs the *built binary* and checks
the parts that only exist once a process is running: the two MCP transports, the
three AI wire protocols (against a local mock endpoint), the CLI and the
Docker image's healthcheck.

Run it after a build:

    cargo build
    python3 tools/smoke_test.py            # uses target/debug/pinsight
    python3 tools/smoke_test.py --release  # uses target/release/pinsight

A display server is NOT needed: `pinsight --mcp` and `pinsight mcp-http` are the
headless paths, and this script is what proves they stay headless.

Exit code 0 when every check passes, 1 otherwise (with a list of failures).
"""
from __future__ import annotations

import argparse
import base64
import http.server
import json
import os
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.request
import zlib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

failures: list[str] = []
checks = 0


def check(name: str, ok: bool, detail: str = "") -> None:
    global checks
    checks += 1
    if ok:
        print(f"  ok   {name}")
    else:
        print(f"  FAIL {name}{': ' + detail if detail else ''}")
        failures.append(name)


def free_port() -> int:
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    port = s.getsockname()[1]
    s.close()
    return port


def png_bytes(w: int, h: int, rgb=(200, 80, 60)) -> bytes:
    """A minimal valid PNG, written by hand so the script needs no Pillow."""

    def chunk(tag: bytes, data: bytes) -> bytes:
        return (
            struct.pack(">I", len(data))
            + tag
            + data
            + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
        )

    raw = b"".join(b"\x00" + bytes(rgb) * w for _ in range(h))
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(raw))
        + chunk(b"IEND", b"")
    )


def make_config(home: str, **overrides) -> str:
    """Write a config into `home` and return the PINSIGHT_CONFIG_DIR value."""
    cfg_dir = os.path.join(home, "cfg")
    os.makedirs(os.path.join(home, "shots"), exist_ok=True)
    os.makedirs(cfg_dir, exist_ok=True)
    cfg = {"save_dir": os.path.join(home, "shots")}
    cfg.update(overrides)
    with open(os.path.join(cfg_dir, "config.json"), "w") as f:
        json.dump(cfg, f)
    return cfg_dir


def env_for(cfg_dir: str, home: str) -> dict:
    env = dict(os.environ)
    env["PINSIGHT_CONFIG_DIR"] = cfg_dir
    env["HOME"] = home
    # No display: the headless paths must not need one.
    env.pop("DISPLAY", None)
    env.pop("WAYLAND_DISPLAY", None)
    return env


class MockAi(http.server.BaseHTTPRequestHandler):
    """One mock endpoint that answers in whichever protocol was asked for."""

    seen: list[dict] = []
    reply_override: dict | None = None

    def log_message(self, *a):
        pass

    def do_POST(self):
        n = int(self.headers.get("Content-Length", 0))
        body = self.rfile.read(n)
        MockAi.seen.append(
            {
                "path": self.path,
                "headers": {k.lower(): v for k, v in self.headers.items()},
                "body": body.decode("utf-8", "replace"),
            }
        )
        if MockAi.reply_override is not None:
            reply = MockAi.reply_override
        elif "messages" in self.path:
            reply = {"content": [{"type": "text", "text": "claude answer"}]}
        elif "generateContent" in self.path:
            reply = {
                "candidates": [{"content": {"parts": [{"text": "gemini answer"}]}}]
            }
        else:
            reply = {"choices": [{"message": {"content": "openai answer"}}]}
        payload = json.dumps(reply).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)


def start_mock() -> tuple[http.server.HTTPServer, int]:
    server = http.server.HTTPServer(("127.0.0.1", 0), MockAi)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server, server.server_address[1]


def run_stdio(binary: str, env: dict, messages: list[dict]) -> list[dict]:
    inp = "".join(json.dumps(m) + "\n" for m in messages)
    p = subprocess.run(
        [binary, "--mcp"], input=inp, text=True, capture_output=True, timeout=60, env=env
    )
    out = []
    for line in p.stdout.splitlines():
        line = line.strip()
        if not line:
            continue
        out.append(json.loads(line))
    return out


def wait_health(port: int, timeout: float = 20.0) -> bool:
    deadline = time.time() + timeout
    while time.time() < deadline:
        try:
            urllib.request.urlopen(f"http://127.0.0.1:{port}/health", timeout=1).read()
            return True
        except Exception:
            time.sleep(0.1)
    return False


def http_token(proc) -> str:
    """Read the bearer token printed by `pinsight mcp-http` at startup."""
    deadline = time.time() + 20
    while time.time() < deadline:
        line = proc.stdout.readline()
        if not line:
            break
        if line.startswith("Authorization:"):
            return line.split(":", 1)[1].strip()
    return ""


def http_post(port: int, token: str, body) -> tuple[int, str]:
    """POST `body` to /mcp with `token` ("" = unauthenticated). A `str` body
    is sent verbatim (for the malformed-JSON check); else JSON-encoded."""
    data = body.encode() if isinstance(body, str) else json.dumps(body).encode()
    headers = {"Content-Type": "application/json"}
    if token:
        headers["Authorization"] = token
    req = urllib.request.Request(
        f"http://127.0.0.1:{port}/mcp",
        data=data,
        headers=headers,
    )
    try:
        r = urllib.request.urlopen(req, timeout=30)
        return r.status, r.read().decode()
    except urllib.error.HTTPError as e:
        return e.code, e.read().decode()


# ---------------------------------------------------------------- checks


def check_mcp_stdio(binary: str, tmp: str, image: str) -> None:
    print("MCP stdio (--mcp, headless)")
    home = os.path.join(tmp, "stdio")
    cfg_dir = make_config(home)
    env = env_for(cfg_dir, home)
    msgs = [
        {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}},
        {"jsonrpc": "2.0", "method": "notifications/initialized"},
        {"jsonrpc": "2.0", "id": 2, "method": "tools/list"},
        {"jsonrpc": "2.0", "id": 3, "method": "ping"},
        {"jsonrpc": "2.0", "id": 4, "method": "resources/list"},
        {"jsonrpc": "2.0", "id": 5, "method": "prompts/list"},
        {"jsonrpc": "2.0", "id": 6, "method": "bogus/method"},
        {"jsonrpc": "2.0", "id": 7, "method": "tools/call",
         "params": {"name": "does_not_exist", "arguments": {}}},
    ]
    out = run_stdio(binary, env, msgs)
    by_id = {m.get("id"): m for m in out}
    init = by_id.get(1, {})
    check(
        "initialize answers with serverInfo",
        init.get("result", {}).get("serverInfo", {}).get("name") == "pinsight",
        json.dumps(init)[:200],
    )
    check(
        "initialize names its protocol version when the client omits it",
        init.get("result", {}).get("protocolVersion") == "2025-06-18",
        json.dumps(init.get("result", {}).get("protocolVersion")),
    )
    tools = by_id.get(2, {}).get("result", {}).get("tools", [])
    names = sorted(t["name"] for t in tools)
    check(
        "tools/list exposes the 11 tools",
        len(names) == 11 and "ai_analyze" in names and "ocr_image" in names,
        f"{len(names)} tools: {names}",
    )
    check(
        "every tool declares a name, a description and an object schema",
        all(
            t.get("name")
            and len(t.get("description", "")) > 20
            and t.get("inputSchema", {}).get("type") == "object"
            for t in tools
        ),
    )
    check("ping answers with an empty result", by_id.get(3, {}).get("result") == {})
    check(
        "resources/list and prompts/list answer with empty lists",
        by_id.get(4, {}).get("result", {}).get("resources") == []
        and by_id.get(5, {}).get("result", {}).get("prompts") == [],
    )
    check(
        "an unknown method is a -32601 JSON-RPC error",
        by_id.get(6, {}).get("error", {}).get("code") == -32601,
        json.dumps(by_id.get(6)),
    )
    call7 = by_id.get(7, {}).get("result", {})
    check(
        "an unknown tool is an isError result, not a crash",
        call7.get("isError") is True
        and "unknown tool" in call7.get("content", [{}])[0].get("text", ""),
        json.dumps(call7)[:200],
    )
    check(
        "a notification gets no response at all",
        not any(m.get("id") is None and "result" in m for m in out),
    )

    # The UI-backed tools must fail at once, headless.
    started = time.time()
    out = run_stdio(
        binary,
        env,
        [
            {"jsonrpc": "2.0", "id": 1, "method": "tools/call",
             "params": {"name": "get_status", "arguments": {}}},
            {"jsonrpc": "2.0", "id": 2, "method": "tools/call",
             "params": {"name": "capture_region",
                        "arguments": {"x": 0, "y": 0, "width": 8, "height": 8}}},
        ],
    )
    elapsed = time.time() - started
    texts = []
    for m in out:
        r = m.get("result", {})
        texts.append(r.get("content", [{}])[0].get("text", ""))
    check(
        "UI tools fail with 'needs the PinSight window' instead of hanging",
        all("needs the PinSight window" in t for t in texts) and len(texts) == 2,
        json.dumps(texts)[:200],
    )
    check(
        "…and they fail immediately (under 5 s)",
        elapsed < 5.0,
        f"{elapsed:.1f}s",
    )

    # A garbage line must not take the server down.
    p = subprocess.run(
        [binary, "--mcp"],
        input="not json\n" + json.dumps({"jsonrpc": "2.0", "id": 9, "method": "ping"}) + "\n",
        text=True,
        capture_output=True,
        timeout=30,
        env=env,
    )
    lines = [json.loads(l) for l in p.stdout.splitlines() if l.strip()]
    check(
        "a malformed line is a parse error and the server keeps serving",
        any(m.get("error", {}).get("code") == -32700 for m in lines)
        and any(m.get("id") == 9 for m in lines),
        p.stdout[:200],
    )


def check_mcp_http(binary: str, tmp: str) -> None:
    print("MCP HTTP (mcp-http, headless)")
    home = os.path.join(tmp, "http")
    port = free_port()
    cfg_dir = make_config(home, mcp_http_port=port)
    env = env_for(cfg_dir, home)
    proc = subprocess.Popen(
        [binary, "mcp-http", "--port", str(port)],
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    try:
        up = wait_health(port)
        token = http_token(proc)
        check("mcp-http prints a bearer token at startup", bool(token))
        check("the endpoint comes up and answers /health", up)
        if not up:
            return
        st, b = http_post(port, "", {"jsonrpc": "2.0", "id": 0, "method": "ping"})
        check("POST /mcp without a token is rejected (401)", st == 401, f"{st} {b[:80]}")
        body = json.loads(urllib.request.urlopen(f"http://127.0.0.1:{port}/health").read())
        check(
            "/health names the service and the version",
            body.get("server") == "pinsight" and body.get("endpoint") == "/mcp",
            json.dumps(body),
        )

        st, b = http_post(port, token,
            {"jsonrpc": "2.0", "id": 1, "method": "initialize"})
        check("POST /mcp: initialize over HTTP", st == 200 and "pinsight" in b)
        st, b = http_post(port, token,
            {"jsonrpc": "2.0", "id": 2, "method": "tools/list"})
        check("POST /mcp: tools/list over HTTP", st == 200 and len(json.loads(b)["result"]["tools"]) == 11)
        st, b = http_post(
            port, token,
            [
                {"jsonrpc": "2.0", "id": 3, "method": "ping"},
                {"jsonrpc": "2.0", "id": 4, "method": "ping"},
            ],
        )
        check("POST /mcp: a batch is answered message by message", st == 200 and len(json.loads(b)) == 2)
        st, b = http_post(port, token,
            {"jsonrpc": "2.0", "method": "notifications/initialized"})
        check("POST /mcp: a notification is 202 with no body", st == 202 and b == "", f"{st} {b[:60]}")
        st, b = http_post(port, token,
            "{not json")
        check("POST /mcp: garbage is a 400 parse error", st == 400 and "-32700" in b, f"{st} {b[:80]}")
        try:
            urllib.request.urlopen(f"http://127.0.0.1:{port}/nope", timeout=5)
            check("an unknown path is a 404", False)
        except urllib.error.HTTPError as e:
            check("an unknown path is a 404", e.code == 404)

        # The healthcheck subcommand is what the Docker image's HEALTHCHECK runs.
        hc = subprocess.run(
            [binary, "healthcheck", "--port", str(port)],
            env=env, capture_output=True, text=True, timeout=20,
        )
        check("pinsight healthcheck exits 0 against a live endpoint", hc.returncode == 0, hc.stderr[:120])
        hc = subprocess.run(
            [binary, "healthcheck", "--port", str(free_port())],
            env=env, capture_output=True, text=True, timeout=20,
        )
        check("pinsight healthcheck exits non-zero against a dead port", hc.returncode != 0)

        # ocr_image runs on the MCP thread; a white image with no text is a
        # clean, fast answer (needs Tesseract on this machine, so tolerate the
        # "not available" message rather than failing the whole run).
        st, b = http_post(
            port, token,
            {"jsonrpc": "2.0", "id": 5, "method": "tools/call",
             "params": {"name": "ocr_image", "arguments": {"path": IMAGE}}},
        )
        d = json.loads(b)
        text = d["result"]["content"][0]["text"]
        ok = d["result"]["isError"] is False or "Tesseract OCR is not available" in text
        check("ocr_image runs (or reports a missing engine, not a crash)", ok, text[:160])

        st, b = http_post(
            port, token,
            {"jsonrpc": "2.0", "id": 6, "method": "tools/call",
             "params": {"name": "ocr_image", "arguments": {}}},
        )
        d = json.loads(b)
        check(
            "ocr_image without an image is a clear error",
            d["result"]["isError"] is True
            and "path" in d["result"]["content"][0]["text"],
            d["result"]["content"][0]["text"][:120],
        )
    finally:
        proc.terminate()
        try:
            proc.communicate(timeout=10)
        except subprocess.TimeoutExpired:
            proc.kill()


def check_ai_protocols(binary: str, tmp: str) -> None:
    print("AI protocols (against a local mock endpoint)")
    server, mock_port = start_mock()
    try:
        for provider, want_path, want_reply in (
            ("openai", "/v1/chat/completions", "openai answer"),
            ("anthropic", "/v1/messages", "claude answer"),
            ("google", "/v1beta/models/test-model:generateContent?key=sk-test", "gemini answer"),
        ):
            home = os.path.join(tmp, f"ai-{provider}")
            base = (
                f"http://127.0.0.1:{mock_port}/v1beta"
                if provider == "google"
                else f"http://127.0.0.1:{mock_port}/v1"
            )
            cfg_dir = make_config(
                home,
                ai={
                    "enabled": True,
                    "provider": provider,
                    "base_url": base,
                    "api_key": "sk-test",
                    "model": "test-model",
                },
            )
            env = env_for(cfg_dir, home)
            MockAi.seen.clear()
            p = subprocess.run(
                [binary, "ai", IMAGE, "--json", "--no-ocr"],
                env=env, capture_output=True, text=True, timeout=60,
            )
            ok = p.returncode == 0
            got = None
            if ok:
                got = json.loads(p.stdout)
                ok = got.get("answer") == want_reply and got.get("provider") == provider
            check(
                f"CLI ai speaks the {provider} protocol",
                ok,
                (p.stdout or p.stderr)[:200],
            )
            if MockAi.seen:
                req = MockAi.seen[0]
                check(
                    f"{provider}: the request goes to {want_path.split('?')[0]}",
                    req["path"] == want_path,
                    req["path"],
                )
                h = req["headers"]
                if provider == "openai":
                    check(
                        "openai: Authorization: Bearer carries the key",
                        h.get("authorization") == "Bearer sk-test",
                        str(h.get("authorization")),
                    )
                elif provider == "anthropic":
                    check(
                        "anthropic: x-api-key + anthropic-version, no bearer",
                        h.get("x-api-key") == "sk-test"
                        and h.get("anthropic-version") == "2023-06-01"
                        and "authorization" not in h,
                        json.dumps({k: v for k, v in h.items() if k in ("x-api-key", "anthropic-version", "authorization")}),
                    )
                else:
                    check(
                        "google: key in the query string, no auth header",
                        "key=sk-test" in req["path"]
                        and "authorization" not in h
                        and "x-api-key" not in h,
                        req["path"],
                    )

        # --provider overrides the configured protocol for one call.
        home = os.path.join(tmp, "ai-override")
        cfg_dir = make_config(
            home,
            ai={
                "enabled": True,
                "provider": "openai",
                "base_url": f"http://127.0.0.1:{mock_port}/v1",
                "api_key": "sk-test",
                "model": "test-model",
            },
        )
        env = env_for(cfg_dir, home)
        MockAi.seen.clear()
        p = subprocess.run(
            [binary, "ai", IMAGE, "--json", "--no-ocr", "--provider", "anthropic"],
            env=env, capture_output=True, text=True, timeout=60,
        )
        ok = p.returncode == 0 and json.loads(p.stdout or "{}").get("provider") == "anthropic"
        check("--provider anthropic overrides the configured protocol", ok, (p.stdout or p.stderr)[:160])
        check(
            "…and the request really went to /messages",
            bool(MockAi.seen) and MockAi.seen[0]["path"] == "/v1/messages",
            MockAi.seen[0]["path"] if MockAi.seen else "(no request)",
        )

        # The MCP tool carries the same overrides, per call.
        port = free_port()
        home = os.path.join(tmp, "ai-mcp")
        cfg_dir = make_config(
            home,
            mcp_http_port=port,
            ai={
                "enabled": True,
                "provider": "openai",
                "base_url": f"http://127.0.0.1:{mock_port}/v1",
                "api_key": "sk-test",
                "model": "test-model",
            },
        )
        env = env_for(cfg_dir, home)
        proc = subprocess.Popen(
            [binary, "mcp-http", "--port", str(port)],
            env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
        )
        try:
            check("MCP HTTP comes up for the ai_analyze check", wait_health(port))
            ai_token = http_token(proc)
            check("ai MCP HTTP prints its bearer token", bool(ai_token))
            st, b = http_post(
                port, ai_token,
                {"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                 "params": {"name": "ai_analyze",
                            "arguments": {"path": IMAGE, "prompt": "what is this"}}},
            )
            d = json.loads(b)
            text = d["result"]["content"][0]["text"]
            ok = d["result"]["isError"] is False and "openai answer" in text
            check("MCP ai_analyze answers through the configured protocol", ok, text[:160])

            st, b = http_post(
                port, ai_token,
                {"jsonrpc": "2.0", "id": 2, "method": "tools/call",
                 "params": {"name": "ai_analyze",
                            "arguments": {"path": IMAGE, "prompt": "q",
                                          "provider": "google",
                                          "model": "gemini-test"}}},
            )
            d = json.loads(b)
            text = d["result"]["content"][0]["text"]
            check(
                "MCP ai_analyze honours the per-call provider/model",
                d["result"]["isError"] is False
                and "gemini answer" in text
                and "gemini-test" in text,
                text[:200],
            )

            # A provider named on the call cannot bypass the key check.
            cfg_dir2 = make_config(
                os.path.join(tmp, "ai-nokey"),
                mcp_http_port=port + 1,
                ai={"enabled": True, "provider": "anthropic",
                    "base_url": "https://api.anthropic.com/v1",
                    "api_key": "", "model": "claude-sonnet-4-5"},
            )
            home2 = os.path.join(tmp, "ai-nokey")
            proc2 = subprocess.Popen(
                [binary, "mcp-http", "--port", str(port + 1)],
                env=env_for(cfg_dir2, home2), stdout=subprocess.PIPE,
                stderr=subprocess.PIPE, text=True,
            )
            try:
                if wait_health(port + 1):
                    token2 = http_token(proc2)
                    st, b = http_post(
                        port + 1, token2,
                        {"jsonrpc": "2.0", "id": 3, "method": "tools/call",
                         "params": {"name": "ai_analyze",
                                    "arguments": {"path": IMAGE, "prompt": "q"}}},
                    )
                    d = json.loads(b)
                    text = d["result"]["content"][0]["text"]
                    check(
                        "a cloud provider with no key is refused before any request",
                        d["result"]["isError"] is True and "not configured" in text,
                        text[:160],
                    )
            finally:
                proc2.terminate()
                try:
                    proc2.communicate(timeout=10)
                except subprocess.TimeoutExpired:
                    proc2.kill()
        finally:
            proc.terminate()
            try:
                proc.communicate(timeout=10)
            except subprocess.TimeoutExpired:
                proc.kill()
    finally:
        server.shutdown()


def check_cli(binary: str, tmp: str) -> None:
    print("CLI basics")
    home = os.path.join(tmp, "cli")
    cfg_dir = make_config(home)
    env = env_for(cfg_dir, home)
    p = subprocess.run([binary, "--version"], env=env, capture_output=True, text=True, timeout=20)
    check("--version prints the version and exits 0", p.returncode == 0 and "PinSight" in p.stdout, p.stdout[:80])
    p = subprocess.run([binary, "help"], env=env, capture_output=True, text=True, timeout=20)
    check("`pinsight help` prints usage", p.returncode == 0 and "USAGE" in p.stdout, p.stdout[:120])
    for cmd, needle in (("ai", "pinsight ai"), ("healthcheck", "healthcheck")):
        p = subprocess.run([binary, cmd, "--help"], env=env, capture_output=True, text=True, timeout=20)
        check(f"`pinsight {cmd} --help` prints usage", p.returncode == 0 and needle.lower() in p.stdout.lower(), p.stdout[:120])
    p = subprocess.run([binary, "ai", "--provider"], env=env, capture_output=True, text=True, timeout=20)
    check("a malformed --provider is rejected", p.returncode != 0, p.stdout[:80])
    p = subprocess.run([binary, "ai", IMAGE, "--provider", "nope"], env=env, capture_output=True, text=True, timeout=20)
    check("an unknown provider name is rejected with a clear message", p.returncode != 0 and "unknown provider" in p.stderr.lower(), p.stderr[:160])


def main() -> int:
    global IMAGE
    ap = argparse.ArgumentParser()
    ap = argparse.ArgumentParser()
    ap.add_argument("--release", action="store_true", help="use target/release/pinsight(.exe)")
    ap.add_argument("--binary", default=None)
    args = ap.parse_args()
    profile = "release" if args.release else "debug"
    name = "pinsight.exe" if os.name == "nt" else "pinsight"
    binary = args.binary or os.path.join(ROOT, "target", profile, name)
    if not args.binary and not os.path.exists(binary):
        # CI builds only `cargo build --release`, and may point CARGO_TARGET_DIR
        # somewhere else entirely - so when there is no debug binary, look for
        # the release one before giving up.
        alt = os.environ.get("CARGO_TARGET_DIR")
        alt = os.path.join(alt, profile, name) if alt else None
        for cand in (alt, os.path.join(ROOT, "target", "release", name)):
            if cand and os.path.exists(cand):
                binary = cand
                break
    if not os.path.exists(binary):
        print(f"no binary at {binary} - run `cargo build` first", file=sys.stderr)
        return 2
    print(f"binary: {binary}")

    tmp = tempfile.mkdtemp(prefix="pinsight-smoke-")
    IMAGE = os.path.join(tmp, "test.png")
    with open(IMAGE, "wb") as f:
        f.write(png_bytes(120, 60))
    try:
        check_mcp_stdio(binary, tmp, IMAGE)
        check_mcp_http(binary, tmp)
        check_ai_protocols(binary, tmp)
        check_cli(binary, tmp)
    finally:
        shutil.rmtree(tmp, ignore_errors=True)

    print()
    if failures:
        print(f"{len(failures)} of {checks} checks FAILED:")
        for f in failures:
            print(f"  - {f}")
        return 1
    print(f"all {checks} checks passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
