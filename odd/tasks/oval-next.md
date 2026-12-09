Oval Next (0.6): native Rust desktop UI replacing Tauri, same look, better engine.
Branch: oval-next. Delivery: ask-on-risk. Runner: cargo test (new crates under next/).

## Specs
- S1: "eliminar Tauri y su interfaz basada en HTML/CSS/JavaScript, sustituyéndola por una solución gráfica nativa, preferentemente desarrollada íntegramente en Rust"
- S2: "No quiero un rediseño ni una reinterpretación de la interfaz." Oval window, real transparency, click-through outside the oval, grip, double-click reset, tabs Enlace/Canal/Directo, dark/light.
- S3: "La decisión debe estar respaldada por una prueba de concepto" (Slint vs Iced vs egui vs Qt).
- S4: engine separated from UI, Tokio, typed events, real cancel, no orphan processes.
- S5: profiles Conservador/Equilibrado/Alto rendimiento, global connection cap.
- S6: Instagram profiles in Canal, cookies.txt import, no stored passwords.
- S7: formats MP4/MKV/WebM, MP3/M4A/Opus/WAV/FLAC (honest), resolutions best..360p.
- S8: benchmarks original vs Next, same machine and links.
- S9: "No destruir la aplicación actual." Old app stays buildable until replaced.

## Tasks
- T1 S3 inline: Slint PoC — done (a30a4a8)
- T2 S3 inline: Iced PoC, Slint chosen — done (a30a4a8)
- T3 S4 inline: engine reused via oval-host shim — done (a30a4a8)
- T4 S2 inline: full UI port, elliptical window, E2E — done (a30a4a8)
- T5 inline: containers, audio formats, cookies.txt — done (915b1a9)
- T6 inline: profiles light/balanced/max with global connection cap — done
- T7 inline: SHA-256 verification of engine archives, bridge thread cap — done; bridge token not done (breaks the published extension; same-user processes could read it anyway); archives still buffered in RAM
- T8 partial: speed 480p balanced: 1 = 41 MB/11 s, 3 = 136 MB/12 s (11.3 MB/s), 8 = 217 MB/15 s (14.4 MB/s). 0.5.5 uses the same yt-dlp args (8 fragments), not driven headless. Linux build not checked.
- T9 pending: Instagram profile listing (blocked: yt-dlp 2026.12.06 marks instagram:user broken)

## Log
- L1 (2026-12-09): user pasted the full "PROYECTO: OVAL NEXT" spec (stages 1-10, sections 1-20).
- L2 (2026-12-09): Stage 1 done: docs/next/audit.md, docs/next/baseline.md.
- L3 (2026-12-09): user: "okey arranca hacer el nuevo oval 0.6 creo"
- L4 2026-12-09: user: "hace todo proba todo y que funcione todas las funciones … y que el ovalo sea un ovalo". Ellipse verified at 1000x600 (screenshot) and click-through follows it. Release: 13.8 MB exe, 93 MB WS idle vs 374 MB for 0.5.5, window in 189 ms. E2E: tabs, link download, menu, channel grid (138 Blender Studio videos, virtualized scroll), resize reset, click-through all pass.
- L5 2026-12-09: user: "Sí, seguí". Hashes verified against live yt-dlp SHA2-256SUMS; bridge: 403 without header and for web origins, 40 parallel requests OK; menu now scrolls inside the oval.
