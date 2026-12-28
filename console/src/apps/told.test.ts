import { expect, test } from "bun:test";
import { standing, toldFrom } from "./told.ts";

const said = (value: string | null, secret: boolean) => ({
  template: "grafana",
  title: "Grafana",
  where: { text: "In the settings.", address: null },
  settings: [{ field: "one", value, secret, optional: false, note: null }],
  first: [],
  notes: [],
  once_added: null,
  tried: true,
  version: "1",
});

test("no secret is kept with what is to be put where", () => {
  const kept = toldFrom(said('{"id":"a","secret":"s3cret"}', true), "s3cret");
  expect(JSON.stringify(kept)).not.toContain("s3cret");
  const [one] = kept.settings;
  expect(standing(one?.parts ?? null, "s3cret")).toBe('{"id":"a","secret":"s3cret"}');
  expect(standing(one?.parts ?? null, "another")).toBe('{"id":"a","secret":"another"}');
  expect(standing(one?.parts ?? null, undefined)).toBeNull();
});

test("a value that holds a secret which cannot be found in it is not kept", () => {
  for (const [value, secret] of [
    ["encoded", "s3cret"],
    ["s3cret", null],
    ["s3cret", ""],
    [null, "s3cret"],
  ] as const) {
    expect(toldFrom(said(value, true), secret).settings[0]?.parts).toBeNull();
  }
});

test("a value without a secret is shown with or without one", () => {
  const [one] = toldFrom(said("https://grafana.example.com", false), null).settings;
  expect(standing(one?.parts ?? null, undefined)).toBe("https://grafana.example.com");
});
