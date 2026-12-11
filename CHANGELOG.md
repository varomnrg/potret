# Changelog

## v0.3.1

### Fixed

- The capture screen's colour swatches and thickness dots were blank, and the **Upload** button
  could look black. The app's security policy dropped inline style attributes; all styling now
  lives in style sheets, so the gold app colour and the five swatches show.
- The camera mark in Settings showed without its lens cut-out (same cause).

## v0.3.0

Annotate before you share.

- After you select an area, a tool bar appears with eight tools: **arrow** (A), **rectangle** (R),
  **highlighter** (H), **text** (T), **numbered steps** (N), **blur** (B), **pen** (P) and **line**
  (L). **V** selects and moves marks. A **filled** rectangle (F) is opaque: filled black is the
  redact tool.
- Five colours (1–5) and three thicknesses (`[` and `]`); the last colour, thickness and filled
  choice are remembered. Hold Shift to snap lines and arrows to 45°.
- **⌘Z** undoes and **⇧⌘Z** redoes. Click a mark to move it, Delete removes it. Marks cannot be
  resized, and once a mark exists the selection is locked (Esc and start again to change it).
- Enter, ⌘C and ⌥Enter send the annotated image. Marks are burned into the pixels first, so a
  filled rectangle or a blur hides what is under it for good. Blur is a strong pixelation. With no
  marks, the image is cropped exactly as in v0.2.0.
- New menu item **Capture in 3 s**: a 3, 2, 1 countdown in the menu bar, then the screen freezes,
  so you can open a menu first.

### Fixed

- Esc now cancels the capture screen straight away; before, it did nothing until you clicked or
  moved into the overlay.
- Started from a full-screen app, the capture screen now appears over that app instead of on the
  desktop Space.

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
