import { expect, test } from "bun:test";
import { staysHere } from "./address-bar.ts";

const here = "https://id.example.com/console/northwind/groups?open=group.1";
const click = {
  button: 0,
  metaKey: false,
  ctrlKey: false,
  shiftKey: false,
  altKey: false,
  defaultPrevented: false,
};
const link = (href: string) => ({ href, target: "", download: false });

test("a link to a page of the console is followed without loading it", () => {
  for (const href of ["https://id.example.com/console", "/console/northwind?open=app.1"]) {
    expect(staysHere(click, link(href), here)).toBe(true);
  }
});

test("everything else is the browser's", () => {
  for (const href of [
    "https://id.example.com/apps",
    "https://id.example.com/consoles",
    "https://id.example.com/console/_sign-in?to=/console",
    "https://id.example.com.evil.example/console",
    "http://id.example.com/console",
    "/console/northwind/groups#main",
  ]) {
    expect(staysHere(click, link(href), here)).toBe(false);
  }
  const page = "/console/northwind";
  for (const other of [{ button: 1 }, { metaKey: true }, { ctrlKey: true }, { shiftKey: true }]) {
    expect(staysHere({ ...click, ...other }, link(page), here)).toBe(false);
  }
  expect(staysHere(click, { ...link(page), target: "_blank" }, here)).toBe(false);
  expect(staysHere(click, { ...link(page), download: true }, here)).toBe(false);
});
