import { expect, test } from "bun:test";
import { found } from "./found.ts";

const all = [
  { name: "grafana", title: "Grafana", cannot: null },
  { name: "home-assistant", title: "Home Assistant", cannot: null },
  { name: "slack", title: "Slack", cannot: "SAML alone." },
];

const names = (typed: string) => {
  const { offered, not } = found(all, typed);
  return [offered.map((one) => one.name), not.map((one) => one.name)];
};

test("typing finds by any part of a name, and keeps apart what cannot be added", () => {
  expect(names("")).toEqual([["grafana", "home-assistant"], ["slack"]]);
  expect(names(" GRAF ")).toEqual([["grafana"], []]);
  expect(names("homeass")).toEqual([["home-assistant"], []]);
  expect(names("Home Assistant")).toEqual([["home-assistant"], []]);
  expect(names("sla")).toEqual([[], ["slack"]]);
  expect(names("wiki")).toEqual([[], []]);
});
