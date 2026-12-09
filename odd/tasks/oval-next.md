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
- T1 S3 inline: Slint PoC oval window (transparency, shape, click-through, tab glider) — in progress
- T2 S3 inline: Iced PoC same checks, compare RAM/startup
- T3 S4 inline: extract engine crate (downloads/tools/engine) without Tauri
- T4 S2 inline: full UI port
- T5..: per pasted spec stages 5-10

## Log
- L1 (2026-12-09): user pasted the full "PROYECTO: OVAL NEXT" spec (stages 1-10, sections 1-20).
- L2 (2026-12-09): Stage 1 done: docs/next/audit.md, docs/next/baseline.md.
- L3 (2026-12-09): user: "okey arranca hacer el nuevo oval 0.6 creo"
