# potret

Screenshot an area on your Mac and get a [gambar](https://github.com/varomnrg/gambar) link.

Press **⌘⇧2** (or click the camera in the menu bar → **Capture area**). Every screen freezes and
dims. Drag an area, or click a window to select it, then adjust the box with its handles (or move
it). Choose what to do with it:

| Key | Button | Does |
|---|---|---|
| **Enter** | Upload | uploads and copies the link |
| **⌘C** | Copy image | copies the image only; nothing is uploaded |
| **⌥Enter** | Markdown | uploads and copies `![title](link)` |
| **Esc** | | cancels; nothing is uploaded |

Once an area is selected, a tool bar offers eight marks: arrow, rectangle, highlighter, text,
numbered steps, blur, pen and line. Keys: `A` arrow, `R` rectangle (`F` fills it; a filled black
rectangle is the redact), `H` highlighter, `T` text, `N` steps, `B` blur, `P` pen, `L` line, `V`
select and move; `1`–`5` colours, `[` `]` thickness; **⌘Z** / **⇧⌘Z** undo and redo; click a mark
to move it, **Delete** removes it. Marks are burned into the image before it is copied or
uploaded, so a filled rectangle or blur hides what is under it for good (blur is a strong
pixelation, so use a filled rectangle for secrets). The menu's **Capture in 3 s** freezes the
screen after a countdown, so you can open a menu first.

A magnifier shows the exact pixels while you drag or resize. The menu's **Recent** lists your last
five uploads with thumbnails; click one to copy its link again. **Capture with macOS tool** is the
old system selection, as a fallback.

*potret* is Indonesian for "portrait" or "to take a picture".

## Install

```sh
curl -fsSL https://github.com/varomnrg/potret/releases/latest/download/install.sh | sh
```

The installer downloads the latest release, checks its SHA-256, puts `potret.app` in
`/Applications` and starts it. Run the same line again to update. It needs macOS 12 or later on
Apple Silicon or Intel.

## Set up (once)

1. In gambar, open **Connect** and make an agent token named `potret`.
2. In potret's **Settings…**, paste the token and press **Save**. **Test connection** checks it. The
   token is stored in your macOS Keychain, never in a file.
3. On the first capture, macOS asks for **Screen Recording** permission. Allow potret in
   System Settings → Privacy & Security → Screen & System Audio Recording.

Releases are ad-hoc signed, not signed with an Apple Developer ID. macOS treats each update as a new
app, so it asks for Screen Recording permission again after each update.

## What it does

- Every screenshot is **public by link**, titled `Screenshot <date time>` and tagged `potret` in
  gambar.
- After a successful upload the local file is deleted.
- If an upload fails, the screenshot is kept in `~/Pictures/potret/`, the notification says why, and
  the menu's **Retry last upload** sends it again.
- The server defaults to `https://gambar.taurelio.dev`; you can change it in Settings for your own
  gambar.

A potret token can upload to and manage your gambar like any agent token. If it leaks, revoke it on
gambar's Connect page.

## How it works

potret uses gambar's existing agent interface: one MCP `create_upload_session` call with the
token, then a multipart upload of the file to the session address. The upload logic lives in
`crates/potret-core` (plain Rust, tested on Linux against a real gambar). The menu-bar app in `app/`
is a [Tauri](https://tauri.app) 2 shell. On ⌘⇧2 it runs macOS's `screencapture` once per display to
freeze the screens, shows one borderless overlay window per display (`app/ui/overlay.html`), and
crops the selection from the frozen image in Rust (exact Retina pixels). With marks, the page
draws the selection and the marks into one canvas (`app/ui/annotate.js`) and sends that PNG. The geometry (crop,
window hit-test, Markdown text) and the Recent list are in `potret-core` and tested on Linux.

## Develop

```sh
scripts/test-gambar        # potret-core tests against a disposable gambar container (Docker)
cargo clippy -p potret     # the app itself builds only on macOS
scripts/annotate-test      # annotation model and flatten tests in headless Chromium
scripts/overlay-preview    # renders the capture screen in headless Chromium (6 states) to /tmp/potret-preview
```

Releases are built by GitHub Actions on macOS when a `v*` tag is pushed: a universal (arm64 +
x86_64) `potret.app`, ad-hoc signed, zipped, with `SHA256SUMS` and `install.sh`.

## License

MIT
