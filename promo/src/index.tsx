import React from "react";
import { AbsoluteFill, Audio, Composition, Img, Sequence, interpolate, registerRoot, staticFile, useCurrentFrame } from "remotion";
import { Backdrop, Finish, Scene, Shot, Split, Sub, Swap, Title, useIn } from "./parts";
import { FPS, sec, theme } from "./theme";

const clamp = { extrapolateLeft: "clamp", extrapolateRight: "clamp" } as const;
const center: React.CSSProperties = { alignItems: "center", justifyContent: "center", textAlign: "center", gap: 36 };

const Logo: React.FC<{ file: string; width: number; style?: React.CSSProperties }> = ({ file, width, style }) => (
  <Img src={staticFile(file)} style={{ width, height: width, ...style }} />
);

/** The old logo winds up, the new one slams in, and the X lands on the name. */
const Intro: React.FC = () => {
  const frame = useCurrentFrame();
  const first = useIn(0, theme.spring.bouncy);
  const hit = sec(1.8);
  const mark = hit + 12;
  const windup = interpolate(frame, [sec(1.1), hit], [0, 1], { ...clamp, easing: theme.ease.in });
  const slam = interpolate(frame, [hit, hit + 7], [0, 1], { ...clamp, easing: theme.ease.out });
  const xSlam = interpolate(frame, [mark, mark + 6], [0, 1], { ...clamp, easing: theme.ease.out });
  const shake = (from: number, force: number) =>
    frame >= from && frame < from + 14 ? Math.sin((frame - from) * 2.7) * (1 - (frame - from) / 14) * force : 0;
  const flash = interpolate(frame, [hit - 1, hit, hit + 12], [0, 1, 0], { ...clamp, easing: theme.ease.out });
  const ring = (from: number) => interpolate(frame, [from, from + 22], [0, 1], { ...clamp, easing: theme.ease.out });
  const tremble = Math.sin(frame * 3.1) * windup * 9;
  return (
    <AbsoluteFill style={{ ...center, gap: 20, transform: `translate(${shake(hit, 46) + shake(mark, 22)}px, ${shake(hit, 30)}px)` }}>
      <div style={{ position: "relative", width: 480, height: 480 }}>
        {[hit, hit + 5].map((from) => (
          <div key={from} style={{ position: "absolute", inset: 0, borderRadius: "50%", border: `${14 * (1 - ring(from))}px solid ${theme.colors.mint}`, opacity: frame >= from ? 1 - ring(from) : 0, transform: `scale(${0.8 + 1.8 * ring(from)})` }} />
        ))}
        {frame < hit ? (
          <Logo file="logo-old.png" width={480} style={{ opacity: first, transform: `translateX(${tremble}px) scale(${(0.7 + 0.3 * first) * (1 - 0.3 * windup)})` }} />
        ) : (
          <Logo file="logo-new.png" width={480} style={{ transform: `scale(${2.7 - 1.7 * slam}) rotate(${(1 - slam) * -18}deg)`, filter: `blur(${(1 - slam) * 14}px)` }} />
        )}
      </div>
      <div style={{ display: "flex", alignItems: "baseline", gap: 34, height: 190, fontSize: 150, fontWeight: 800, color: theme.colors.text, letterSpacing: "0.04em" }}>
        <span style={{ opacity: first, transform: `translateY(${(1 - first) * 40}px)` }}>{frame < hit ? "oval" : "Oval"}</span>
        {frame >= mark ? (
          <span style={{ display: "inline-block", color: theme.colors.mint, transform: `scale(${4 - 3 * xSlam}) rotate(${(1 - xSlam) * 40}deg)`, opacity: 0.2 + 0.8 * xSlam, textShadow: `0 0 50px ${theme.colors.mint}88` }}>X</span>
        ) : null}
      </div>
      <AbsoluteFill style={{ background: theme.colors.mint, opacity: flash, mixBlendMode: "screen" }} />
    </AbsoluteFill>
  );
};

const Memory: React.FC = () => {
  const frame = useCurrentFrame();
  const grow = (from: number) => interpolate(frame, [from, from + sec(1)], [0, 1], { ...clamp, easing: theme.ease.out });
  const rows = [
    { label: "Oval 0.5", mb: 104, color: theme.colors.line, at: 8 },
    { label: "Oval X", mb: 53, color: theme.colors.mint, at: 22 },
  ];
  return (
    <AbsoluteFill style={{ ...center, gap: 54 }}>
      <Title text="La mitad de memoria" />
      {rows.map((r) => (
        <div key={r.label} style={{ display: "flex", alignItems: "center", gap: 36, width: 1300, color: theme.colors.text, fontSize: 44, fontWeight: 700, opacity: grow(r.at), transform: `translateX(${(1 - grow(r.at)) * -60}px)` }}>
          <div style={{ width: 220, textAlign: "right" }}>{r.label}</div>
          <div style={{ height: 76, width: (r.mb / 104) * 820 * grow(r.at), background: r.color, borderRadius: 999 }} />
          <div style={{ fontVariantNumeric: "tabular-nums" }}>{Math.round(r.mb * grow(r.at))} MB</div>
        </div>
      ))}
      <Sub text="Memoria privada en reposo, medida en Windows 11" delay={40} />
    </AbsoluteFill>
  );
};

const Chips: React.FC<{ items: string[]; delay: number }> = ({ items, delay }) => (
  <div style={{ display: "flex", flexWrap: "wrap", gap: 18, justifyContent: "center", maxWidth: 1500 }}>
    {items.map((label, i) => (
      <Chip key={label} label={label} delay={delay + i * 4} />
    ))}
  </div>
);

const Chip: React.FC<{ label: string; delay: number }> = ({ label, delay }) => {
  const p = useIn(delay, theme.spring.snappy);
  return (
    <div style={{ padding: "18px 36px", borderRadius: 999, background: theme.colors.card, border: `2px solid ${theme.colors.line}`, color: theme.colors.text, fontSize: 36, fontWeight: 650, opacity: p, transform: `translateY(${(1 - p) * 40}px) scale(${0.85 + 0.15 * p})` }}>
      {label}
    </div>
  );
};

const Extension: React.FC = () => (
  <AbsoluteFill style={{ ...center, gap: 48 }}>
    <Title text="Y una extensión para el navegador" size={78} />
    <Sub text="Un panel sobre el video que estás viendo; Oval hace la descarga." delay={10} />
    <Chips delay={18} items={["Video completo", "Clips con IN y OUT", "Transcripción", "Miniatura", "Directos de Twitch y Kick"]} />
  </AbsoluteFill>
);

/** The record stops: a question for those who cannot stand an oval. */
const Question: React.FC = () => {
  const frame = useCurrentFrame();
  const p = useIn(sec(0.7), theme.spring.bouncy);
  const jolt = frame < 12 ? Math.sin(frame * 2.4) * (12 - frame) * 3 : 0;
  return (
    <AbsoluteFill style={{ ...center, transform: `translateX(${jolt}px)` }}>
      <div style={{ opacity: p, transform: `scale(${0.7 + 0.3 * p})` }}>
        <Title text="¿Un óvalo te da TOC?" size={120} delay={sec(0.7)} />
      </div>
    </AbsoluteFill>
  );
};

/** Oval becomes square. */
const Squared: React.FC = () => {
  const frame = useCurrentFrame();
  const at = sec(1.4);
  const m = interpolate(frame, [at, at + 14], [0, 1], { ...clamp, easing: theme.ease.inOut });
  return (
    <AbsoluteFill style={{ flexDirection: "row", alignItems: "center", padding: "0 100px", gap: 80 }}>
      <div style={{ width: 660, display: "flex", flexDirection: "column", gap: 28 }}>
        {frame < at ? <Title text="Tranqui." size={96} /> : <Title text="Cuadrada. Para vos." size={96} delay={at} />}
        <Sub text="Se cambia en Ajustes. No juzgamos. Bueno, un poquito." delay={at + 14} />
      </div>
      <div style={{ flex: 1, position: "relative", height: 900 }}>
        <div style={{ position: "absolute", inset: 0, display: "flex", alignItems: "center", justifyContent: "center", opacity: 1 - m, transform: `scale(${1 - 0.2 * m})` }}>
          <Shot name="es-home" width={860} />
        </div>
        {frame >= at ? (
          <div style={{ position: "absolute", inset: 0, display: "flex", alignItems: "center", justifyContent: "center", transform: `rotate(${(1 - m) * -14}deg)` }}>
            <Shot name="es-square" width={860} square delay={at} />
          </div>
        ) : null}
      </div>
    </AbsoluteFill>
  );
};

const Outro: React.FC = () => {
  const frame = useCurrentFrame();
  const p = useIn(0, theme.spring.bouncy);
  const name = useIn(22, theme.spring.bouncy);
  return (
    <AbsoluteFill style={center}>
      <Logo file="logo-new.png" width={270} style={{ opacity: p, transform: `translateY(${Math.sin(frame / 25) * 7}px) scale(${0.7 + 0.3 * p})` }} />
      <Title text="Menos uso de RAM. Más compatibilidad." size={70} delay={8} />
      <div style={{ display: "flex", gap: 30, fontSize: 132, fontWeight: 800, color: theme.colors.text, opacity: name, transform: `scale(${1.8 - 0.8 * name})` }}>
        <span>Oval</span>
        <span style={{ color: theme.colors.mint, textShadow: `0 0 44px ${theme.colors.mint}88` }}>X</span>
      </div>
      <Sub text="Pronto en la mayor cantidad posible de plataformas y repositorios oficiales." delay={34} />
      <Sub text="github.com/xXKuroiKenshiXx/Oval" delay={44} />
    </AbsoluteFill>
  );
};

/** Each scene: length in seconds and what it shows. */
const SCENES: [number, React.ReactNode][] = [
  [4, <Intro />],
  [3, <Split title="Nativa, escrita en Rust" sub="La ventana la dibuja la propia app, sin navegador incrustado."><Shot name="es-home" /></Split>],
  [3.5, <Split flip title="Video o audio, como quieras" sub="Pegás el enlace y elegís la calidad."><Swap names={["es-link", "es-quality"]} every={1.5} /></Split>],
  [2.5, <Split title="Y listo" sub="La descarga queda en tu carpeta."><Shot name="es-done" /></Split>],
  [4, <Split flip title="Canales enteros: vos elegís" sub="Buscá dentro del canal y marcá solo lo que querés."><Swap names={["es-channel", "es-picked"]} every={1.5} /></Split>],
  [4, <Split title="Directos y más sitios" sub="Twitch, Kick, Vimeo, Odysee, Bilibili y muchos más."><Swap names={["es-twitch", "es-kick", "es-vimeo"]} every={1.3} /></Split>],
  [3, <Split flip title="Más resolución y más cuadros" sub="Mejora con IA opcional: se instala solo si aceptás."><Shot name="es-fps" /></Split>],
  [3, <Memory />],
  [3, <Extension />],
  [2.5, <Question />],
  [4.5, <Squared />],
  [5, <Outro />],
];

const Promo: React.FC = () => {
  let at = 0;
  return (
    <AbsoluteFill style={{ fontFamily: theme.font }}>
      <Backdrop />
      {SCENES.map(([seconds, node], i) => {
        const from = sec(at);
        at += seconds;
        return (
          <Sequence key={i} from={from} durationInFrames={sec(seconds)}>
            {i === SCENES.length - 1 ? node : <Scene seconds={seconds}>{node}</Scene>}
            {i > 0 && i < 9 ? <Audio src={staticFile("whoosh.wav")} volume={0.22} /> : null}
          </Sequence>
        );
      })}
      <Finish />

      {/* sound */}
      <Audio src={staticFile("music.wav")} volume={(f) => (f < sec(2.4) ? 0.25 : 0.65)} />
      <Sequence from={sec(1.05)}><Audio src={staticFile("riser.wav")} volume={0.7} /></Sequence>
      <Sequence from={sec(1.8)}><Audio src={staticFile("boom.wav")} volume={1} /></Sequence>
      <Sequence from={sec(2.2)}><Audio src={staticFile("boom.wav")} volume={0.8} /></Sequence>
      <Sequence from={sec(2.2)}><Audio src={staticFile("chime.wav")} volume={0.8} /></Sequence>
      <Sequence from={sec(37.7)}><Audio src={staticFile("boom.wav")} volume={0.6} /></Sequence>
      <Sequence from={sec(30)}><Audio src={staticFile("scratch.wav")} volume={1} /></Sequence>
      <Sequence from={sec(30.7)}><Audio src={staticFile("pop.wav")} volume={0.7} /></Sequence>
      <Sequence from={sec(33.9)}><Audio src={staticFile("knock.wav")} volume={1} /></Sequence>
      <Sequence from={sec(37)}><Audio src={staticFile("outro.wav")} volume={0.7} /></Sequence>
    </AbsoluteFill>
  );
};

const Root: React.FC = () => (
  <Composition id="Promo" component={Promo} durationInFrames={sec(40 + 2)} fps={FPS} width={1920} height={1080} />
);

registerRoot(Root);
