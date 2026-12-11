# potret for coding agents

- Rust 1.95.0 (`rust-toolchain.toml`). Workspace: `crates/potret-core` (upload client, plain Rust,
  builds and tests on Linux) and `app/` (Tauri 2 menu-bar shell, builds only on macOS).
- Checks: `cargo fmt --all --check`, `cargo clippy -p potret-core --all-targets -- -D warnings`,
  `scripts/test-gambar` (needs Docker; runs a pinned gambar image with a throwaway token). The app is
  compiled and linted on the macOS CI job. `scripts/overlay-preview` renders the capture screen in
  headless Chromium (states idle, window hover, dragging, adjusted); check the four PNGs differ and
  look right. Set `FONT_DIR` on a host without fonts; `DARK=1` renders the dark theme. The preview
  applies the app's real CSP.
- **No inline `style="…"` attributes in `app/ui/*.html`.** Tauri adds a nonce to `style-src`, which
  turns off `'unsafe-inline'`, so the webview drops them silently. Put styles in the page's
  `<style>` block; setting `el.style` from JavaScript is fine. Load `potret://` images with
  `crossOrigin = 'anonymous'` so the canvas is not tainted.
- Capture screen: `app/ui/overlay.{html,js}` runs once per display; `app/src/mac.rs` holds the
  macOS-only glue (displays, window list, cursor, window level). Geometry and the Recent list are in
  `potret-core` and tested on Linux.
- The token must never reach a file, a log, an error message or `Debug` output; the upload-session
  URL is also a secret. `token_never_in_errors` guards both.
- UI work: the settings page uses vendored rupa v0.1.2 files in `app/ui/rupa/` (hashes in its
  `MANIFEST` equal rupa's). Read rupa's `DESIGN.md` for that version first. potret's app colour is
  `--rupa-app-gold`.
- Dependencies and Actions are pinned exactly; the release version lives in `Cargo.toml`
  (`workspace.package.version`) and `app/tauri.conf.json` and must equal the tag.
- Annotation (v0.3.0): `app/ui/annotate.js` is the mark model, renderer and flatten (plain script,
  no modules); `overlay.js` drives it. `scripts/annotate-test` runs `app/ui/annotate.test.html`
  (properties P1–P4: flatten, blur, undo, steps) in headless Chromium and exits non-zero on a
  failure; set `FONT_DIR` on a host without fonts. No marks means the Rust `act` crop, unchanged;
  marks go through `act_png`. `style.rs` in `potret-core` validates the saved style (P5). Keep
  `#ink` after `#sel` in `overlay.html`, or the selection's dim shadow covers the marks.
- Capture screen on macOS: the overlay windows are built hidden, given
  `CanJoinAllSpaces | FullScreenAuxiliary | Stationary | IgnoresCycle` and the screen-saver level
  (`mac::prepare_overlay`), then ordered front; only the one under the pointer becomes key. Esc is a
  global shortcut while a session is open, routed through the pages first (`potret-escape`). Neither
  can be tested on Linux.
