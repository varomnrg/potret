# potret

Screenshot an area on your Mac and get a [gambar](https://github.com/varomnrg/gambar) link.

Press **⌘⇧2** (or click the camera in the menu bar → **Capture area**), select an area, and a few
seconds later the image's public link is on your clipboard. Press **Esc** while selecting to cancel;
nothing is uploaded.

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
is a [Tauri](https://tauri.app) 2 shell that runs macOS's own `screencapture -i`.

## Develop

```sh
scripts/test-gambar        # potret-core tests against a disposable gambar container (Docker)
cargo clippy -p potret     # the app itself builds only on macOS
```

Releases are built by GitHub Actions on macOS when a `v*` tag is pushed: a universal (arm64 +
x86_64) `potret.app`, ad-hoc signed, zipped, with `SHA256SUMS` and `install.sh`.

## License

MIT
