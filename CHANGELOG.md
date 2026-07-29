# Changelog

All notable changes to Grabbit are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Security

- Prevent yt-dlp argument injection via the URL field. Links are now
  validated as `http`/`https` on the backend and passed after a `--`
  end-of-options separator, so a crafted "URL" can no longer be
  interpreted as a yt-dlp option (e.g. `--config-location`, `--exec`).
  A matching `http(s)` gate was added to the frontend queue path.

### Added

- Clipboard read: a copied link is auto-filled into the URL field when
  the window regains focus.
- Desktop notifications when a download completes or fails while the
  window is in the background.
- "Open path" support to reveal downloaded files and the destination
  folder in the system file manager.

## [1.0.0]

### Added

- Download video or audio from any yt-dlp-supported site.
- Quality presets: Best, 4K (2160p), 1080p, and MP3 audio extraction.
- Playlist downloading (opt-in per link).
- Use cookies from an installed browser for authenticated downloads.
- Video metadata probing with a title/thumbnail preview before download.
- In-progress download cancellation.
- Download history with persistence across sessions and retry support.
- Bundled, self-updating yt-dlp and ffmpeg installed into a
  user-writable directory (no admin rights required for updates).
- Signed auto-updates via the Tauri updater (minisign verification).

[Unreleased]: https://github.com/Braunson/grabbit/compare/v1.0.0...HEAD
[1.0.0]: https://github.com/Braunson/grabbit/releases/tag/v1.0.0
