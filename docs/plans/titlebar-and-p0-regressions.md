# Custom title bar · P0 regression coverage (2026-12-18)

Follow-up to the architecture audit (`security-and-perf-hardening.md`) and the
UI complaints on Issue #1.

## P0 regression coverage
- The two P0 fixes (MCP HTTP bearer/Host/CORS guard, `&'static mut PinCtx`
  modal re-entrancy guard) were already in `main` from PR #20. Confirmed and
  strengthened:
  - `modal_guard` moved from the Windows-only `imp` module to module scope, so
    `modal_guard_blocks_reentrant_context_access` runs in the Linux CI job
    (it was previously Windows-only and never exercised by the amd64/arm64
    pipelines).
  - New `http_preflight_never_grants_cross_origin_reads` asserts a browser
    CORS preflight (`Origin` + `Access-Control-Request-*`) gets no
    `Access-Control-Allow-*` header — the DNS-rebinding / screenshot-theft
    boundary stays closed.

## UI — the "last-century" window chrome
- Native OS caption replaced by a self-painted, theme-matching title bar:
  - app mark + "PinSight", one drag handle, double-click to toggle fullscreen,
    minimize / fullscreen-restore / close buttons, 6 px edge + 16 px corner
    resize grips forwarded to winit's native resize.
  - on by default via `ui_prefs.custom_titlebar`; Settings → Appearance
    toggles it live (`ViewportCommand::Decorations`), so the native frame can
    be restored. Font-scaled height (34–52 px) with a pure-function test.
  - "Start fullscreen" (`ui_prefs.start_fullscreen`) can keep the window out of
    the way on single-display desks; the title bar restores it.
- Home top area de-duplicated: the per-page header "MCP off" pill was removed
  (it duplicated the capability strip); the strip is now one quiet line
  instead of a tall card, keeping the capture hero above the fold.

## Validation
- `cargo fmt --all --check`, `cargo clippy --all-targets -- -D warnings`,
  `cargo test --all-targets` (362 passed / 0 failed).
- Xvfb + openbox + xdotool: drag moves window, fullscreen fills the screen and
  the title bar restores it, resize grip grows the window, custom bar on/off via config both render,
  light/dark themes, zh/en. Font subsets regenerated.
