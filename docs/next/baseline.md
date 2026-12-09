# Oval 0.5.5 baseline (before Oval Next)

Machine: Windows 11 Enterprise 10.0.26200, 2560x1440. Measured 2026-12-09 on the installed
NSIS build (`%LOCALAPPDATA%\Oval\oval.exe`), 3 cold-ish runs, 8 s settle before sampling.

| Metric | Run 1 | Run 2 | Run 3 |
|---|---|---|---|
| Launch to window handle (ms) | 141 | 47 | 46 |
| Processes in tree | 7 | 7 | 7 |
| Working set, whole tree (MB) | 401 | 374 | 374 |
| Private bytes, whole tree (MB) | 275 | 275 | 276 |
| Close (WM_CLOSE to exit, ms) | 37 | 50 | 64 |

Disk: install folder 44.8 MB; data folder 96.8 MB, of which 96.7 MB is the WebView2 profile
(`EBWebView`) and 0.1 MB yt-dlp plugins.

Limits of this baseline:
- "Launch to window handle" is not "interactive": the WebView paints after the handle exists.
- Download-speed baselines (1/3/8 parallel, fragment counts) are not measured yet; they need a
  fixed public test set and repeated runs to separate network and server variance.
