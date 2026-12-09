Oval X 1.0: AI upscaling/FPS, settings popup, rename, responsive, self-update, then web SPA and promo video.
Branch: oval-next. Delivery: work-unit commits, no push. Tests: cargo test in next/oval + next/tests/ui_e2e.ps1.

## Specs
- S1 Responsive: "Prioriza también que la aplicación sea responsive en todo sentido."
- S2 AI upscaling: "cuando el video no está en la resolución, por ejemplo ... 1440p o 4K, que metamos una inteligencia artificial de reescalado y de mejora, tipo anime 4K ... las mejores ... gratuitas". Optional: "¿quieres instalar tal reescaladores?" offered at install/first need.
- S3 FPS: "descargar un video a una tasa de FPS que vos desees ... 25, 10, ... 30, 120, 144 240, personalizado".
- S4 IA badge: "en los recuadros que no está disponible el video va a decir IA ... este video no soporta tal resolución o tal FPS, pero será descargado a la máxima resolución posible ... y se utilizará inteligencia artificial para alcanzar dicha resolución o dichos FPS".
- S5 Settings popup (round), shows "Oval X" and the version; settings icon round.
- S6 Rename to Oval X, version decided by scope (1.0.0 chosen), logo with "una x en el medio negra media opacidad".
- S7 Self-update: "cuando salga una nueva versión en el repositorio y abras la aplicación te diga, che, hay una nueva aplicación, querés actualizar" for Windows, AppImage, Flatpak; asks every launch.
- S8 Web: simple SPA with the promo video, a repo button and an OS-detected download button with logo, recommending the right asset per distro.
- S9 Promo video (last, after web): opens with the name/version change and logo X; "Menos uso ram menos espacio en disco más velocidad más compatibilidad oval x"; also on GitHub README.

## Tasks
- T1 S2 inline: Video2X 6.4.0 verified (Real-ESRGAN, Anime4K, RIFE) — evidence in Log
- T2 S2-S4 inline: probe max height/fps, quality+FPS menus with IA badge and notice, AI post-processing
- T3 S2 inline: optional AI pack install (pinned SHA-256) offered on first need
- T4 S5-S6 inline: rename Oval X 1.0.0, logo X, round settings popup
- T5 S1 inline: responsive pass
- T6 S7 inline: updater
- T7 S8 inline: web SPA
- T8 S9 inline: promo video

## Log
- L1 2026-12-09 user request (verbatim, abridged quotes in Specs above; full text in session transcript).
- L2 2026-12-09 user: "Sí, probalo". Video2X 6.4.0 windows zip sha256 0337b6dcae2bad2fd13e43fbdb73ef728d2f6289f37cc3617e87ac3a1a5cf793 (release publishes no digests, so the hash is pinned). On "Me at the zoo" 320x240@15: realesrgan x4 -> 1280x960 7 s; libplacebo anime4k -> 1280x960 5 s; rife x2 -> 30 fps 2 s; audio kept, duration equal. Gotcha: ncnn processors (realesrgan, rife) exit 0xC0000005 after "Video processed successfully" on this RTX 3090 Ti + AMD iGPU box; success must be judged by the log line + valid output, not the exit code. animevideov3 looks painterly on real footage: use realesrgan-plus for "Real", anime4k/animevideov3 for "Anime".
- L3 (2026-12-09): bitrate switch, sounds, platform colors, page sniffing, IG/X listing via gallery-dl done on oval-next. 57 tests pass; page sniffing verified end to end on a local page. Not verified: sounds by ear, gallery-dl install and real IG/X profiles (needs user cookies), Drive and Chinese sites, Linux.
