import type { Problem } from "../lib/problem.ts";
import { words } from "./accent.words.ts";

/** The custom properties of tokens.css that belong to the accent. */
export interface AccentProperties {
  "--accent": string;
  "--accent-hover": string;
  "--on-accent": string;
  "--on-accent-soft": string;
  "--in-accent": string;
}

export type Accent =
  | { ok: true; properties: AccentProperties }
  | { ok: false; problem: Problem };

/** Red, green and blue, each from 0 to 1. */
type Rgb = [number, number, number];

/** WCAG AA for text of any size. */
const READABLE = 4.5;

const clamp = (x: number) => Math.min(1, Math.max(0, x));
const toLinear = (c: number) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
const toGamma = (c: number) => (c <= 0.0031308 ? c * 12.92 : 1.055 * c ** (1 / 2.4) - 0.055);

const luminance = ([r, g, b]: Rgb) =>
  0.2126 * toLinear(r) + 0.7152 * toLinear(g) + 0.0722 * toLinear(b);

export const contrast = (a: Rgb, b: Rgb): number => {
  const x = luminance(a);
  const y = luminance(b);
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
};

const oklchToRgb = (l: number, c: number, h: number): Rgb => {
  const rad = (h * Math.PI) / 180;
  const a = c * Math.cos(rad);
  const b = c * Math.sin(rad);
  const lms = [
    (l + 0.3963377774 * a + 0.2158037573 * b) ** 3,
    (l - 0.1055613458 * a - 0.0638541728 * b) ** 3,
    (l - 0.0894841775 * a - 1.291485548 * b) ** 3,
  ] as const;
  const mix = (x: number, y: number, z: number) =>
    clamp(toGamma(x * lms[0] + y * lms[1] + z * lms[2]));
  return [
    mix(4.0767416621, -3.3077115913, 0.2309699292),
    mix(-1.2684380046, 2.6097574011, -0.3413193965),
    mix(-0.0041960863, -0.7034186147, 1.707614701),
  ];
};

const rgbToHue = ([r, g, b]: Rgb): number => {
  const [lr, lg, lb] = [toLinear(r), toLinear(g), toLinear(b)];
  const l = Math.cbrt(0.4122214708 * lr + 0.5363325363 * lg + 0.0514459929 * lb);
  const m = Math.cbrt(0.2119034982 * lr + 0.6806995451 * lg + 0.1073969566 * lb);
  const s = Math.cbrt(0.0883024619 * lr + 0.2817188376 * lg + 0.6299787005 * lb);
  const a = 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s;
  const bb = 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s;
  return (Math.atan2(bb, a) * 180) / Math.PI;
};

/** Chroma of a colour, to keep a grey's text grey. */
const chromaOf = ([r, g, b]: Rgb) => Math.max(r, g, b) - Math.min(r, g, b);

const hslToRgb = (h: number, s: number, l: number): Rgb => {
  const f = (n: number) => {
    const k = (n + h / 30) % 12;
    return l - s * Math.min(l, 1 - l) * Math.max(-1, Math.min(k - 3, 9 - k, 1));
  };
  return [f(0), f(8), f(4)];
};

/** A number of a CSS colour function; a percentage is that share of `whole`. */
const component = (value: string, whole: number): number => {
  const match = /^([+-]?(?:\d+\.?\d*|\.\d+))(%|deg)?$/.exec(value);
  if (!match) return Number.NaN;
  const n = Number(match[1]);
  return match[2] === "%" ? (n / 100) * whole : n;
};

type Read = { rgb: Rgb; alpha: number } | undefined;

const readHex = (hex: string): Read => {
  const long = hex.length <= 4 ? [...hex].map((d) => d + d).join("") : hex;
  if (long.length !== 6 && long.length !== 8) return undefined;
  const at = (i: number) => Number.parseInt(long.slice(i, i + 2), 16) / 255;
  return { rgb: [at(0), at(2), at(4)], alpha: long.length === 8 ? at(6) : 1 };
};

const readFunction = (name: string, inside: string): Read => {
  const [x, y, z, a, more] = inside.split(/[\s,/]+/).filter((p) => p !== "");
  if (x === undefined || y === undefined || z === undefined || more !== undefined) return undefined;
  const alpha = a === undefined ? 1 : component(a, 1);
  let rgb: Rgb;
  if (name === "rgb" || name === "rgba") {
    rgb = [component(x, 255) / 255, component(y, 255) / 255, component(z, 255) / 255];
  } else if (name === "hsl" || name === "hsla") {
    const hue = ((component(x, 360) % 360) + 360) % 360;
    rgb = hslToRgb(hue, clamp(component(y, 100) / 100), clamp(component(z, 100) / 100));
  } else {
    rgb = oklchToRgb(component(x, 1), component(y, 0.4), component(z, 360));
  }
  if ([...rgb, alpha].some(Number.isNaN)) return undefined;
  return { rgb: [clamp(rgb[0]), clamp(rgb[1]), clamp(rgb[2])], alpha: clamp(alpha) };
};

const read = (colour: string): Read => {
  const value = colour.trim().toLowerCase();
  const hex = /^#([0-9a-f]{3,8})$/.exec(value);
  if (hex?.[1] !== undefined) return readHex(hex[1]);
  const fn = /^(rgba?|hsla?|oklch)\(([^()]*)\)$/.exec(value);
  if (fn?.[1] !== undefined && fn[2] !== undefined) return readFunction(fn[1], fn[2]);
  return undefined;
};

const hex = (rgb: Rgb) =>
  `#${rgb
    .map((c) =>
      Math.round(c * 255)
        .toString(16)
        .padStart(2, "0"),
    )
    .join("")}`;

/** The colour as a display shows it, so that what is measured is what is seen. */
const shown = ([r, g, b]: Rgb): Rgb => [
  Math.round(r * 255) / 255,
  Math.round(g * 255) / 255,
  Math.round(b * 255) / 255,
];

const mix = (a: Rgb, b: Rgb, share: number): Rgb =>
  shown([
    a[0] + (b[0] - a[0]) * share,
    a[1] + (b[1] - a[1]) * share,
    a[2] + (b[2] - a[2]) * share,
  ]);

const BLACK: Rgb = [0, 0, 0];
const WHITE: Rgb = [1, 1, 1];
const best = (on: Rgb, ...candidates: [Rgb, ...Rgb[]]): Rgb =>
  candidates.reduce((a, b) => (contrast(on, b) > contrast(on, a) ? b : a));

const problem = (kind: "unreadable" | "seeThrough"): Accent => ({
  ok: false,
  problem: { ...words[kind], field: "colour" },
});

/**
 * From an organization's colour, the colour and the text that goes on it. Every pair it
 * returns reads at WCAG AA. It takes #rgb and #rrggbb, rgb(), hsl() and oklch().
 */
export const accentFor = (colour: string): Accent => {
  const got = read(colour);
  if (got === undefined) return problem("unreadable");
  if (got.alpha < 1) return problem("seeThrough");
  const accent = shown(got.rgb);

  // Ink tinted like the colour itself, and plain black or white when that is too faint.
  // One of black and white always reads: the worse of the two is still above 4.5.
  const hue = rgbToHue(accent);
  const tint = chromaOf(accent);
  const dark = shown(oklchToRgb(0.225, Math.min(tint, 0.055), hue));
  const light = shown(oklchToRgb(0.975, Math.min(tint, 0.015), hue));
  const tinted = best(accent, dark, light);
  const ink = contrast(accent, tinted) >= READABLE ? tinted : best(accent, BLACK, WHITE);

  const soft = mix(ink, accent, 0.12);
  const inkIsDark = luminance(ink) < luminance(accent);
  const towardsInk = mix(accent, ink, 0.1);
  const hover =
    contrast(towardsInk, ink) >= READABLE
      ? towardsInk
      : mix(accent, inkIsDark ? WHITE : BLACK, 0.1);

  return {
    ok: true,
    properties: {
      "--accent": hex(accent),
      "--accent-hover": hex(hover),
      "--on-accent": hex(ink),
      "--on-accent-soft": hex(contrast(accent, soft) >= READABLE ? soft : ink),
      "--in-accent": hex(best(ink, inkIsDark ? light : dark, inkIsDark ? WHITE : BLACK)),
    },
  };
};
