import { Easing } from "remotion";

/** Colors, easings and timing for the whole video. */
export const theme = {
  colors: {
    bg: "#0e0f13",
    bgAlt: "#1f2a2a",
    mint: "#3ddc97",
    text: "#ecedf2",
    dim: "#a4a7b4",
    card: "#17181f",
    line: "#2a2c36",
  },
  font: '"Segoe UI Variable Display", "Segoe UI", system-ui, sans-serif',
  ease: {
    out: Easing.bezier(0.16, 1, 0.3, 1),
    inOut: Easing.bezier(0.83, 0, 0.17, 1),
    in: Easing.bezier(0.7, 0, 0.84, 0),
  },
  spring: {
    snappy: { damping: 14, stiffness: 160, mass: 0.6 },
    smooth: { damping: 20, stiffness: 90, mass: 1 },
    bouncy: { damping: 11, stiffness: 170, mass: 0.7 },
  },
} as const;

/** Music is 120 BPM: scene lengths are given in seconds on that grid. */
export const FPS = 30;
export const sec = (s: number) => Math.round(s * FPS);
