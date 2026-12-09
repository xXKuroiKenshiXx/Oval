import React from "react";
import { AbsoluteFill, Img, interpolate, spring, staticFile, useCurrentFrame, useVideoConfig } from "remotion";
import { sec, theme } from "./theme";

const clamp = { extrapolateLeft: "clamp", extrapolateRight: "clamp" } as const;

export const useIn = (delay = 0, config: object = theme.spring.smooth) => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  return spring({ frame: frame - delay, fps, config });
};

export const Backdrop: React.FC = () => {
  const frame = useCurrentFrame();
  const x = 50 + Math.sin(frame / 90) * 18;
  const y = 18 + Math.cos(frame / 120) * 10;
  return (
    <AbsoluteFill
      style={{
        background: `radial-gradient(60% 70% at ${x}% ${y}%, ${theme.colors.bgAlt} 0%, ${theme.colors.bg} 70%), ${theme.colors.bg}`,
      }}
    />
  );
};

/** Vignette and film grain over everything. */
export const Finish: React.FC = () => {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ pointerEvents: "none" }}>
      <AbsoluteFill style={{ background: "radial-gradient(75% 75% at 50% 50%, transparent 60%, rgba(0,0,0,.55) 100%)" }} />
      <svg width="100%" height="100%" style={{ opacity: 0.07, mixBlendMode: "overlay" }}>
        <filter id="grain">
          <feTurbulence type="fractalNoise" baseFrequency="0.85" numOctaves="2" seed={frame % 9} />
        </filter>
        <rect width="100%" height="100%" filter="url(#grain)" />
      </svg>
    </AbsoluteFill>
  );
};

/** Fades and lifts a scene out just before it ends. */
export const Scene: React.FC<{ seconds: number; children: React.ReactNode }> = ({ seconds, children }) => {
  const frame = useCurrentFrame();
  const out = interpolate(frame, [sec(seconds) - 9, sec(seconds)], [0, 1], { ...clamp, easing: theme.ease.in });
  return <AbsoluteFill style={{ opacity: 1 - out, transform: `translateY(${-40 * out}px)` }}>{children}</AbsoluteFill>;
};

export const Title: React.FC<{ text: string; delay?: number; size?: number; color?: string }> = ({
  text,
  delay = 0,
  size = 92,
  color = theme.colors.text,
}) => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  return (
    <div style={{ display: "flex", flexWrap: "wrap", gap: `0 ${size * 0.26}px`, fontSize: size, fontWeight: 750, lineHeight: 1.1, letterSpacing: "-0.025em", color }}>
      {text.split(" ").map((word, i) => {
        const p = spring({ frame: frame - delay - i * 3, fps, config: theme.spring.snappy });
        return (
          <span key={i} style={{ display: "inline-block", opacity: p, transform: `translateY(${(1 - p) * 46}px) scale(${0.9 + 0.1 * p})` }}>
            {word}
          </span>
        );
      })}
    </div>
  );
};

export const Sub: React.FC<{ text: string; delay: number }> = ({ text, delay }) => {
  const p = useIn(delay);
  return (
    <div style={{ fontSize: 36, lineHeight: 1.4, color: theme.colors.dim, opacity: p, transform: `translateY(${(1 - p) * 26}px) scale(${0.97 + 0.03 * p})` }}>
      {text}
    </div>
  );
};

/** The app window, cut out of a 1400 px capture, with a slow push in. */
export const Shot: React.FC<{ name: string; width?: number; square?: boolean; delay?: number }> = ({ name, width = 880, square = false, delay = 0 }) => {
  const frame = useCurrentFrame();
  const p = useIn(delay);
  const crop = square ? CROP.square : CROP.oval;
  const k = width / crop.w;
  const push = interpolate(frame, [0, sec(4)], [1, 1.045], { ...clamp, easing: theme.ease.inOut });
  return (
    <div
      style={{
        width,
        height: crop.h * k,
        overflow: "hidden",
        position: "relative",
        borderRadius: square ? 18 : "50%",
        opacity: p,
        transform: `translateY(${(1 - p) * 90 + Math.sin(frame / 38) * 5}px) scale(${(0.92 + 0.08 * p) * push})`,
        boxShadow: "0 40px 90px rgba(0,0,0,.6)",
      }}
    >
      <Img src={staticFile(`shots/${name}.png`)} style={{ position: "absolute", width: 1400 * k, left: -crop.x * k, top: -crop.y * k }} />
    </div>
  );
};

/** Where the window sits inside a capture (pixels of the 1400 px image). */
export const CROP = {
  oval: { x: 26, y: 26, w: 1348, h: 1348 },
  square: { x: 26, y: 26, w: 1348, h: 1348 },
};

/** Text on one side, the app on the other. */
export const Split: React.FC<{ title: string; sub: string; flip?: boolean; children: React.ReactNode }> = ({ title, sub, flip, children }) => (
  <AbsoluteFill style={{ flexDirection: flip ? "row-reverse" : "row", alignItems: "center", padding: "0 100px", gap: 80 }}>
    <div style={{ width: 660, display: "flex", flexDirection: "column", gap: 28 }}>
      <Title text={title} size={80} />
      <Sub text={sub} delay={10} />
    </div>
    <div style={{ flex: 1, display: "flex", justifyContent: "center" }}>{children}</div>
  </AbsoluteFill>
);

/** Cuts between captures inside one scene. */
export const Swap: React.FC<{ names: string[]; every: number }> = ({ names, every }) => {
  const frame = useCurrentFrame();
  const i = Math.min(names.length - 1, Math.floor(frame / sec(every)));
  return <Shot name={names[i]} />;
};
