# Changelog

## v0.2.0

The capture screen.

- **⌘⇧2** freezes and dims every screen. Drag an area or click a window, then adjust the box:
  8 handles, move, a `W × H` label and an 8× pixel magnifier.
- **Enter** uploads and copies the link; **⌘C** copies the image only (no upload); **⌥Enter**
  uploads and copies a Markdown image link; **Esc** cancels. The box also has buttons for these.
- Selections are cropped from the full-resolution frozen screen, so Retina shots stay sharp.
- New **Recent** menu: the last five uploads with thumbnails; click one to copy its link. It
  survives restarts and holds public links only.
- New **Capture with macOS tool** menu item: the v0.1.0 selection, as a fallback.
- A failed upload still keeps the PNG in `~/Pictures/potret/` and offers **Retry last upload**.
- macOS asks for Screen Recording permission again after the update.

## v0.1.0

First release.

- Menu-bar app for macOS (Apple Silicon and Intel): **⌘⇧2** or **Capture area** selects an area
  with macOS's own tool, uploads it to gambar, copies the public link and shows a notification.
- Cancelling the selection uploads nothing.
- A failed upload keeps the shot in `~/Pictures/potret/` and offers **Retry last upload**.
- Settings window: gambar token (stored in the Keychain), server address, **Test connection**.
- One-line installer that checks the release's SHA-256.
