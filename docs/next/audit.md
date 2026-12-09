# Oval Next — Stage 1 audit (Oval 0.5.5, commit 5d210de)

Every finding points to code. Items marked "checked OK" were looked for and not found.

## Defects

| # | Severity | Where | Problem | Recommended fix |
|---|---|---|---|---|
| 1 | High | `ui/app.js:307-320` | Window size is saved on every `resize`, including while minimized (Windows reports ~160x28 at -32000,-32000). `restoreSize` applies it with no minimum, so Oval opens as an invisible 160x28 window. Reproduced on this PC. | Skip saving while minimized or below the 460 minimum; clamp on restore to [460, screen]. |
| 2 | Med | `src/bridge.rs:47-51,128` | One OS thread per request, unbounded, each blocking on `block_on`. Long routes (/v1/live, /v1/transcript, /v1/pick-folder) pin threads. | Single async server or bounded pool with timeouts. |
| 3 | Med | `src/bridge.rs:75-82,221-255` | No shared secret: any local process or extension that sets `X-Oval-Client` can queue downloads into any folder or open Explorer on any path. Websites are blocked by CORS preflight. | Per-install pairing token + extension ID allowlist. |
| 4 | Med | `src/tools.rs:17-43,266-307` | yt-dlp, FFmpeg and Deno downloaded from "latest" with no hash or signature check. | Verify published SHA2-256SUMS / `.sha256sum`. |
| 5 | Med | `src/tools.rs:281-293,360-364` | Whole archive held in RAM, tar.xz decompressed into a second full buffer (FFmpeg ~100 MB+). | Stream to a temp file and extract from disk. |
| 6 | Low | `src/tools.rs:95,142` | First install extracts directly into the final folder; a half-extracted install can be treated as valid. | Stage then rename (as the update path at 187-209 does). |
| 7 | Low | `src/tools.rs:127,223` | FFmpeg never updated; Deno only installed when missing. | Versioned update check. |
| 8 | Low | `src/downloads.rs:328-337` | Cancel kills, sleeps a fixed 400 ms, then deletes partials; failed deletes are silent. | Await process exit, retry deletes, report failures. |
| 9 | Low | `src/settings.rs:54` | settings.json written in place, errors ignored. | Write temp + rename; surface errors. |
| 10 | Low | `src/platform.rs:13-31` | Non-Linux unix has no PDEATHSIG; a crash can orphan yt-dlp. (Windows uses a job object; Linux is fine.) | Watchdog/pipe-close detection on those targets. |

Checked OK: zip slip (`tools.rs:310-319`, tested), shell injection (args passed as arrays,
`engine.rs:133-148`), bridge URL scheme filter (`bridge.rs:259`), UTF-8 for yt-dlp I/O.

## Facts that shape Oval Next

- No cookie support exists today (needed for Instagram, Spec §7).
- Concurrency 1-8 (default 3) × `--concurrent-fragments 8` = up to 64 connections, with no global cap.
- One yt-dlp process per download, FFmpeg as its child for merges; live .ts is remuxed separately.
- Earlier measurement (Oct 2026): desktop yt-dlp already reached line speed (~22 MB/s); aria2c was
  slower. Speed gains must come from scheduling and overhead, not the downloader itself.
- RAM baseline is dominated by WebView2 (7 processes, ~374 MB working set, see `baseline.md`).
- Android and iOS run the engine through `plugins/oval-engine` (Kotlin/Swift); the UI there is the
  same web UI. A native desktop UI means mobile needs its own UI decision.

## Must-keep feature inventory

Tabs Enlace / Canal (Vídeos, Shorts, Directos) / Directo; video/audio modes, height or "light"
quality, audio-language choice, clip sections; 1-8 concurrent downloads; channel listing with
cancel; live recording that keeps partial content on stop; daily yt-dlp update, FFmpeg and Deno
install; oval:// deep link; single instance; browser extension bridge (ports 17177/27177/37177);
settings (concurrency, folder) and last tab; transparent 700x700 circular window (14 px inset,
min 460), click-through outside the ellipse, SE resize grip, double-click brand to reset size;
keep-awake while downloading; trash delete; local compression; transcripts and thumbnails;
dark and light themes.

## Visual spec (from `ui/style.css`)

Design stage 672x672 scaled by `min(w,h)/672`. Dark: #24242c / #15151a / #0d0d10, text #f2f2f5,
mint #3ddc97, red #ff5d6c, amber #ffc861. Light: #ffffff / #f3f3f6 / #e9e9ee, text #17171c,
mint #17b878, red #ec3f52. Ease `cubic-bezier(0.22,1,0.36,1)`. Segoe UI Variable. Entrance 0.55 s
from scale .94. Tab pill 300 px, glider 0.35 s; views 0.3-0.4 s fade + 6 px rise. Progress ring
0.4 s, pulse 1.8 s for live. Tiles radius 14, hover -2 px, pressed .97.
