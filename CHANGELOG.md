# Changelog

## v0.1.0

First release.

- Menu-bar app for macOS (Apple Silicon and Intel): **⌘⇧2** or **Capture area** selects an area
  with macOS's own tool, uploads it to gambar, copies the public link and shows a notification.
- Cancelling the selection uploads nothing.
- A failed upload keeps the shot in `~/Pictures/potret/` and offers **Retry last upload**.
- Settings window: gambar token (stored in the Keychain), server address, **Test connection**.
- One-line installer that checks the release's SHA-256.
