import { expect, test } from "bun:test";
import { found } from "./found.ts";

const all = [
  { name: "grafana", title: "Grafana", cannot: null, connects_with: "oidc" },
  { name: "home-assistant", title: "Home Assistant", cannot: null, connects_with: "oidc" },
  { name: "microsoft-365", title: "Microsoft 365", cannot: "SHA-1 alone.", connects_with: null },
  { name: "slack", title: "Slack", cannot: null, connects_with: "saml" },
];

const names = (typed: string) => {
  const { offered, not } = found(all, typed);
  return [offered.map((one) => one.name), not.map((one) => one.name)];
};

test("typing finds by any part of a name, and keeps apart what cannot be added", () => {
  expect(names("")).toEqual([
    ["grafana", "home-assistant"],
    ["microsoft-365", "slack"],
  ]);
  expect(names(" GRAF ")).toEqual([["grafana"], []]);
  expect(names("homeass")).toEqual([["home-assistant"], []]);
  expect(names("Home Assistant")).toEqual([["home-assistant"], []]);
  expect(names("sla")).toEqual([[], ["slack"]]);
  expect(names("wiki")).toEqual([[], []]);
});
