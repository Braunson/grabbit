# Grabbit 🐇

A featherweight, self-healing yt-dlp GUI for Windows. Paste a link, get the video.

The engine updates itself. The app updates itself. Nobody pays for "4K-anything" again.

## The three-layer update system

YouTube breaks yt-dlp every few months. Grabbit heals in three ways, fastest first:

1. **yt-dlp self-updates on every launch** (`yt-dlp -U` against the official GitHub releases). This fixes ~95% of breakage within hours of the yt-dlp team shipping a fix — no action from you.
2. **Every Grabbit release bakes in the freshest yt-dlp** — the GitHub Action downloads it at build time, the installer bundles it, and first-run copies it to `%LOCALAPPDATA%\ca.geekybeaver.grabbit\bin` (user-writable, which is what makes layer 1 possible).
3. **Grabbit updates itself** via the Tauri updater. Push a git tag → CI builds, signs, and publishes a release → his app sees `latest.json` on next launch, downloads, installs, relaunches. You deploying = `git tag v1.0.1 && git push --tags`.

There's also a manual "Update yt-dlp" button in the footer for impatient moments.

## One-time setup (before your first release)

1. **Generate the updater signing keypair** (this is Tauri's own signature so installed apps only accept updates from you — unrelated to Windows code signing):
   ```
   npm run tauri signer generate -- -w $HOME/.tauri/grabbit.key
   ```
   Keep the private key file safe; losing it means shipped apps can never accept another update.
2. **Paste the public key** it prints into `pubkey` in `src-tauri/tauri.conf.json`.
3. **Set the endpoint**: replace `Braunson` with your GitHub username in the same file.
4. **Add two GitHub repo secrets** (Settings → Secrets → Actions):
   - `TAURI_SIGNING_PRIVATE_KEY` — contents of the private key file
   - `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` — the password you chose (or empty string)

## Releasing

```
git tag v1.0.0
git push --tags
```

Wait ~10 min, then grab `Grabbit_1.0.0_x64-setup.exe` from the GitHub release and send it to users once. Every version after that reaches them automatically.

## Building locally

Prerequisites: Rust (rustup.rs), VS Build Tools with C++ workload, Node.

```
npm install
npm run dev      # dev window
npm run build    # installer at src-tauri\target\release\bundle\nsis\
```

Two local-build notes:
- Because `createUpdaterArtifacts` is on, `npm run build` wants the signing key in your env:
  ```powershell
  $env:TAURI_SIGNING_PRIVATE_KEY = Get-Content "$HOME\.tauri\grabbit.key" -Raw
  $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = "yourpassword"
  ```
- To bundle yt-dlp in a local build (optional — the app downloads it on first run if absent):
  ```powershell
  curl.exe -L -o src-tauri\resources\yt-dlp.exe https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe
  ```

## Notes

- **ffmpeg** is intentionally *not* bundled (~90MB) — downloaded once on first run from yt-dlp's official FFmpeg-Builds. It basically never needs updating.
- Unsigned exe → SmartScreen warns on first install: **More info → Run anyway**. Only happens once; auto-updates thereafter don't re-prompt in the same way.
- Quality mapping: Best / 4K / 1080p merge to mp4; "Audio only" extracts mp3. Playlist toggle in the UI.
