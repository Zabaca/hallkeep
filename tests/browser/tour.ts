// A walk past every page about passwords, codes, second steps and getting back in. What is done at each
// is for whoever walks: one looks for what a person would run into, the other takes a picture.

import type { Page } from "@playwright/test";
import type { Hallkeep } from "./hallkeep.ts";
import { digitsOf } from "./post.ts";

const ROBIN = "robin@example.com";
const PASSWORD = "seven green boats";

/** Starts at an installation that is set up, on a page that is signed in. Ends signed out. */
export async function tour(hallkeep: Hallkeep, page: Page, at: (name: string) => Promise<void>) {
  const open = (path: string) => page.goto(`${hallkeep.address}${path}`);
  const press = (name: string) => page.getByRole("button", { name }).click();
  const code = page.getByLabel(/^The six digits/);

  await open("/ways-in");
  await at("ways-in");
  await press("Send a code to it");
  await at("address-code");
  await code.fill(await hallkeep.mailbox.digits(ROBIN));
  await press("This address is mine");

  await open("/ways-in/password");
  await at("set-password");
  await page.getByLabel("Your new password").fill("password1234");
  await press("Set it");
  await at("set-password-mistake");
  await page.getByLabel("Your new password").fill(PASSWORD);
  await press("Set it");

  await open("/ways-in/second-step");
  await at("set-second-step");
  await page.getByText("I cannot use the picture").click();
  const key = await page.locator("code.secret").innerText();
  await code.fill("000000");
  await press("Turn it on");
  await at("set-second-step-mistake");
  await code.fill(digitsOf(key));
  await press("Turn it on");
  await page.locator(".codes").waitFor();
  await at("recovery-codes");
  await page.getByRole("link", { name: "I have written them down" }).click();
  for (const part of await page.locator("summary").all()) await part.click();
  await at("ways-in-all");

  await open("/apps");
  await press("Sign out");
  await open("/sign-in/password");
  await at("password");
  await page.getByLabel("Your email address").fill(ROBIN);
  await page.getByLabel("Your password").fill("not my password");
  await press("Sign in");
  await at("password-mistake");
  await page.getByLabel("Your password").fill(PASSWORD);
  await press("Sign in");
  await page.getByText("I do not have my phone").click();
  await at("second-step");
  await code.fill("000000");
  await press("Go on");
  await at("second-step-mistake");

  await open("/sign-in/code");
  await at("ask-code");
  await page.getByLabel("Your email address").fill(ROBIN);
  await press("Send me a code");
  await code.fill("000000");
  await press("Sign in");
  await at("code-mistake");

  await open("/recover");
  await page.getByText("I am an owner").click();
  await at("ask-recovery");
  await page.getByLabel("Your email address").fill(ROBIN);
  await press("Send me a link");
  await page.getByText("No letter came").click();
  await at("recovery-asked");
  // The letter after the one with digits and the one that says that there are none.
  const link = await hallkeep.mailbox.link(ROBIN, 3);
  await page.goto(link);
  await at("recover-second-step");
  await code.fill(digitsOf(key, 1));
  await press("Go on");
  await at("recover");
  await press("Make your passkey");
  await page.getByText("Choose one of the two.").waitFor();
  await at("recover-mistake");
  await page.getByRole("link", { name: "Set a password instead" }).click();
  await at("recover-password");
  await page.getByLabel("Your new password").fill("eight red kites here");
  await page.getByRole("radio", { name: /^Remove it/ }).check();
  await press("Set it and sign in");
  await open("/apps");
  await at("came-back");
  await page.goto(link);
  await at("recover-over");
  await open("/apps");
  await press("Sign out");
}
