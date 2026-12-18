# Security · Performance · UI hardening (2026-12-18)

Fixes applied from the architect audit table, in priority order.

## P0
- **MCP HTTP unauthenticated + CORS `*`** — every JSON-RPC request now needs
  `Authorization: Bearer <token>` (256-bit token from the OS CSPRNG, printed
  by `pinsight mcp-http`, shown once in Settings, included in the copyable
  client config). `Host` must be `127.0.0.1[:port]` / `localhost[:port]`,
  defeating DNS rebinding. CORS headers removed; `Cache-Control: no-store`
  added. `/health` stays unauthenticated for Docker HEALTHCHECK.
- **`&'static mut PinCtx` reentrancy (Windows)** — a thread-local modal guard
  makes `ctx_from()` return `None` while `TrackPopupMenu(TPM_RETURNCMD)` runs
  its nested message loop, so re-entrant `WM_PAINT` cannot create a second
  `&mut` alias. Guard released on all return paths.

## P1
- **Process-global `STOP_HIT`** — replaced by `hook_stop.rs`, a thread-local
  binding to the *active job's* `Arc<AtomicBool>`. A stop signal now reaches
  only the job whose watcher installed the hook; no stale latch can kill the
  next capture/recording.
- **Secrets in config** — `Config::save()` chmods the config and its `.bak`
  to `0600` on Unix. Proxy password is no longer embedded in the proxy URL;
  it is passed to `reqwest::Proxy::basic_auth` so it cannot leak through an
  error chain. Remote plaintext `http://` AI endpoints are rejected.
- **Self-updater** — batch paths are sanitized (no `"`/`%`/`&`... injection);
  archives are listed with `tar -tf` and any `..`/absolute/drive entry is
  refused before extraction.

## P2 / P3
- MCP HTTP concurrency capped at 8 simultaneous connections (429 beyond).
- Tray `Handle<T>` documented as UI-thread-only; `RegisterClassW` failure is
  logged instead of silently losing the tray icon.
- Single-instance lock file carries a start-time token so a recycled PID
  cannot steal the slot.
- Windows reserved filenames (`CON`, `COM1`, …) prefixed with `_`.
- `Cargo.toml` repository now points at CNB; `cargo audit` added to both CI
  pipelines as an informational step.
- Docs refreshed (`ARCHITECTURE.md`, `AUDIT_2026-11-17.md`).

## UI / performance
- See the "Liquid glass" theme section in this file (added in the same PR).

### Performance / memory
- Gallery thumbnails are now bounded to 256 GPU textures with an insertion-
  ordered eviction queue (`hist_texture_order`), so a large gallery no longer
  retains every decoded thumbnail for the whole session.
- Background (`logic()`) wakeups while the window is hidden reduced from
  100 ms to 250 ms; real events still wake instantly via their repaint hooks.
- MCP HTTP's idle accept loop and the 8-connection cap keep one listener
  thread's CPU near zero and prevent thread/fd exhaustion from many clients.

### UI
- Added a "Liquid glass" appearance toggle (`ui_prefs.liquid_glass`, off by
  default, old configs load via `#[serde(default)]`). It applies translucent
  surfaces, hairline highlight strokes, softer hover/active states and deeper
  shadows — the macOS/iOS visual language — while leaving all contrast-
  critical text colours untouched. 7-language strings and font subsets updated.
