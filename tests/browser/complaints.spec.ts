// What the other tests rest on: a page's complaint fails them, however late it comes.

import { expect, test } from "./hallkeep.ts";

test("what a page complains of once the program is stopped is heard", async ({
  hallkeep,
  page,
  complaints,
}) => {
  await page.goto(hallkeep.address);
  await hallkeep.stop();
  await page.evaluate(() => {
    // What Firefox says of a font that the stop cut, which is let past.
    console.error("downloadable font: download failed (font-family: x): status=2152398924");
    setTimeout(() => {
      throw new Error("after the end");
    });
  });
  await expect.poll(() => complaints).toEqual(["after the end"]);
  complaints.length = 0;
});
