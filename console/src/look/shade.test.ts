import { expect, test } from "bun:test";
import { shaded } from "./shade.ts";

const both =
  '<html lang="en"><picture><source media="(prefers-color-scheme: dark)" srcset="dark.png"><img class="look-picture" src="light.png"></picture>';
const darkAlone =
  '<html lang="en"><picture><img class="look-picture dark-only" src="dark.png"></picture>';

test("the page says its shade, and the picture for dark screens is taken for that shade alone", () => {
  expect(shaded(both, "dark")).toContain('<html data-theme="dark" lang="en">');
  expect(shaded(both, "dark")).toContain('<source media="all" srcset="dark.png">');
  expect(shaded(both, "light")).toContain('<html data-theme="light" lang="en">');
  expect(shaded(both, "light")).toContain('<source media="not all" srcset="dark.png">');
});

test("a picture for dark screens alone is there on a dark one and not on a light one", () => {
  expect(shaded(darkAlone, "dark")).toContain('<img class="look-picture" src="dark.png">');
  expect(shaded(darkAlone, "light")).toContain('<img class="look-picture" hidden src="dark.png">');
});
