import { describe, expect, test } from "bun:test";
import { type AccentProperties, accentFor, contrast } from "./accent.ts";

type Rgb = [number, number, number];
const rgb = (hex: string): Rgb => [
  Number.parseInt(hex.slice(1, 3), 16) / 255,
  Number.parseInt(hex.slice(3, 5), 16) / 255,
  Number.parseInt(hex.slice(5, 7), 16) / 255,
];

const readablePairs = (p: AccentProperties): [string, string][] => [
  [p["--accent"], p["--on-accent"]],
  [p["--accent"], p["--on-accent-soft"]],
  [p["--accent-hover"], p["--on-accent"]],
  [p["--on-accent"], p["--in-accent"]],
];

describe("accentFor", () => {
  test("every colour it takes gets text that reads at WCAG AA", () => {
    // Every mixture of eight levels of each channel: 512 colours, the mid greys among them.
    const levels = ["00", "24", "49", "6d", "92", "b6", "db", "ff"];
    const colours = levels.flatMap((r) =>
      levels.flatMap((g) => levels.map((b) => `#${r}${g}${b}`)),
    );
    for (const colour of [...colours, "#767676", "#777777", "#ff9eb8"]) {
      const result = accentFor(colour);
      if (!result.ok) throw new Error(`${colour} was refused`);
      for (const [under, over] of readablePairs(result.properties)) {
        const got = contrast(rgb(under), rgb(over));
        expect(got, `${colour}: ${over} on ${under}`).toBeGreaterThanOrEqual(4.5);
      }
    }
  });

  test("it gives the cases that the server's sums give", async () => {
    // The server draws the sign-in page by sums of its own (crates/look), so both read this file.
    const file = new URL("../../../crates/look/cases/accent.json", import.meta.url);
    const cases: { colour: string; shades?: AccentProperties; refused?: string }[] =
      await Bun.file(file).json();
    expect(cases.length).toBeGreaterThan(250);
    for (const { colour, shades, refused } of cases) {
      const result = accentFor(colour);
      const got: unknown = result.ok ? result.properties : result.problem.code;
      expect(got, colour).toEqual(shades ?? refused);
    }
  });

  test("the same colour is read from every way of writing it", () => {
    const forms = [
      "#f00",
      "#ff0000",
      "#FF0000FF",
      "rgb(255, 0, 0)",
      "rgb(100% 0% 0% / 1)",
      "hsl(0 100% 50%)",
      " hsl(360deg, 100%, 50%) ",
      "oklch(0.628 0.2577 29.23)",
    ];
    for (const form of forms) {
      const result = accentFor(form);
      expect(result.ok && result.properties["--accent"], form).toBe("#ff0000");
    }
  });

  test("a light colour gets dark text and a dark colour light text", () => {
    const light = accentFor("#ffd9e2");
    const dark = accentFor("#14352b");
    if (!light.ok || !dark.ok) throw new Error("refused");
    const white: Rgb = [1, 1, 1];
    expect(contrast(rgb(light.properties["--on-accent"]), white)).toBeGreaterThan(10);
    expect(contrast(rgb(dark.properties["--on-accent"]), white)).toBeLessThan(1.2);
  });

  test("it says when it cannot: not a colour, or one that shows what is behind it", () => {
    const bad = ["", "pink", "#12345", "#ggg", "rgb(1,2)", "rgb(a b c)", "var(--x)", "url(x)"];
    for (const value of bad) {
      const result = accentFor(value);
      expect(!result.ok && result.problem.code, value).toBe("colour_not_read");
    }
    for (const value of ["#ff000080", "#f008", "rgb(0 0 0 / 50%)", "rgba(0,0,0,0.2)"]) {
      const result = accentFor(value);
      expect(!result.ok && result.problem.code, value).toBe("colour_see_through");
    }
  });
});
