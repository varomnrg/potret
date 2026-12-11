# potret for coding agents

- Rust 1.95.0 (`rust-toolchain.toml`). Workspace: `crates/potret-core` (upload client, plain Rust,
  builds and tests on Linux) and `app/` (Tauri 2 menu-bar shell, builds only on macOS).
- Checks: `cargo fmt --all --check`, `cargo clippy -p potret-core --all-targets -- -D warnings`,
  `scripts/test-gambar` (needs Docker; runs a pinned gambar image with a throwaway token). The app is
  compiled and linted on the macOS CI job. `scripts/overlay-preview` renders the capture screen in
  headless Chromium (states idle, window hover, dragging, adjusted); check the four PNGs differ and
  look right. Set `FONT_DIR` on a host without fonts.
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
