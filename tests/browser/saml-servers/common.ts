// What an admin and the owner do with each server: they set the login up from what the server says of itself, try
// it, and sign in by it.

import { once } from "node:events";
import { writeFileSync } from "node:fs";
import http from "node:http";
import type { Browser, Page } from "@playwright/test";
import { expect } from "../hallkeep.ts";
import { Around, CONSOLE, follow, type Login, OURS, passOn, press } from "../journeys/around.ts";

const port = Number(process.env.SERVER_PORT);

/** Asks the server as somebody outside does, who knows it by its host: what some say of themselves goes by that. */
export async function asks(
  method: string,
  address: string,
  headers: Record<string, string> = {},
  body = "",
): Promise<string> {
  const to = new URL(address);
  const all = {
    ...headers,
    host: to.host,
    "x-forwarded-proto": "https",
    "content-length": `${Buffer.byteLength(body)}`,
  };
  const path = to.pathname + to.search;
  const asked = http.request({ host: "127.0.0.1", port, method, path, headers: all });
  asked.end(body);
  const [said] = (await once(asked, "response")) as [http.IncomingMessage];
  let text = "";
  for await (const part of said.setEncoding("utf8")) text += part;
  const isGood = (said.statusCode ?? 500) < 300;
  expect(isGood, `${method} ${address}: ${said.statusCode} ${text}`).toBe(true);
  return text;
}

/** Hallkeep beside the server, which believes that it is at `host`. */
export const beside = (
  host: string,
  browser: Browser,
  complaints: string[],
  goes: (around: Around) => Promise<void>,
) => {
  const answer: http.RequestListener = (ask, tell) => passOn(port, ask, tell);
  return Around.walk(browser, complaints, { hosts: [host], answer }, goes);
};

/** A login by SAML, and what Hallkeep says of itself for it, which the server is given. */
export async function added(around: Around): Promise<{ login: Login; ours: string }> {
  const login = await around.api("POST", "", { kind: "saml", title: "Northwind" });
  const said = await fetch(`${around.hallkeep.address}${new URL(login.saml.our_id).pathname}`);
  expect(said.ok).toBe(true);
  return { login, ours: await said.text() };
}

type Theirs = {
  issuer: string;
  sign_in_address: string;
  sign_in_host: string;
  certificates: { pem: string; fingerprint: string }[];
};

/** Sets the login up from the server's metadata, as whoever looked at it and said yes. */
export async function given(around: Around, login: Login, text: string): Promise<Theirs> {
  const theirs = await around.api<Theirs>("POST", "/metadata", { text });
  const saml = {
    sign_in_address: theirs.sign_in_address,
    certificates: theirs.certificates.map((one) => one.pem),
  };
  const { notes } = await around.api("GET", `/${login.id}`);
  const isNew = notes.some((note) => note.code === "server_missing");
  await around.api("PATCH", `/${login.id}`, isNew ? { issuer: theirs.issuer, saml } : { saml });
  return theirs;
}

/** Sets off to the server on the page of the try. */
export async function setsOff(page: Page, login: Login) {
  await page.goto(login.try_address);
  await press(page, "Go on to Northwind");
}

/** What the page after the try says, once the browser is back. */
export async function says(page: Page, what: string | RegExp) {
  await page.waitForURL(new RegExp(`^https://${OURS}/outside/`));
  await expect(page.getByRole("main")).toContainText(what);
}

/** Leaves Hallkeep, and not the server. */
export const leaves = (page: Page) => page.context().clearCookies({ domain: OURS });

/** The login is turned on, the owner connects their account there, leaves, and comes in by it. */
export async function comesInByIt(around: Around, page: Page, login: Login) {
  await around.turnOn(login.id);
  await around.connects(page, login.id);
  await leaves(page);
  await page.goto(`https://${OURS}/sign-in`);
  await follow(page, "Go on with Northwind");
  await expect(page).toHaveURL(CONSOLE);
}

/** Keeps each answer that the server sends in the folder SAML_ANSWERS, for whoever wants to look at one. */
export function keeps(page: Page, server: string) {
  const folder = process.env.SAML_ANSWERS;
  let count = 0;
  page.on("request", (one) => {
    const sent = new URLSearchParams(one.postData() ?? "").get("SAMLResponse");
    if (folder && sent) writeFileSync(`${folder}/${server}-${++count}.xml`, Buffer.from(sent, "base64"));
  });
}
