import { expect, test } from "bun:test";
import type { useApi } from "../../api/organization.ts";
import { ProblemError } from "../../lib/problem.ts";
import { askedOf, mayBeKey, readTheirs } from "./read-theirs.ts";
import { words } from "./TheirSide.words.ts";

const saidOf = (pasted: string): string | undefined => {
  try {
    askedOf(pasted);
  } catch (thrown) {
    return thrown instanceof ProblemError ? thrown.problem.title : "another error";
  }
  return undefined;
};

test("what is pasted in place of the metadata is called what it is, and goes nowhere", () => {
  const pages = [
    "<!DOCTYPE html><html></html>",
    "<!doctype HTML>\n<head>",
    '<html lang="en">',
    '<?xml version="1.0"?>\n<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.0 Strict//EN">',
    "<!-- saved from a browser -->\n<!DOCTYPE html>",
  ];
  for (const page of pages) expect(saidOf(page)).toBe(words.webPage);
  for (const certificate of [
    "-----BEGIN CERTIFICATE-----\nMIIB\n-----END CERTIFICATE-----",
    "MIIB\n-----END CERTIFICATE-----",
  ]) {
    expect(saidOf(certificate)).toBe(words.certificate);
  }
  // Without its lines of dashes it may be either, and may be a key: both begin with M.
  const bare = [
    `MIID${"a+/9".repeat(30)}\n${"b".repeat(64)}==`,
    "MC4CAQAwBQYDK2VwBCIEIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
  ];
  for (const one of bare) expect([saidOf(one), mayBeKey(one)]).toEqual([words.bare, true]);
  expect(saidOf("-----BEGIN RSA PRIVATE KEY-----\nMIIE")).toBe(words.privateKey);
  expect(saidOf("MIIE\n-----END PRIVATE KEY-----")).toBe(words.privateKey);
  for (const other of ["<a/>", "app.example.com/m", "-----BEGIN CERTIFICATE-----"]) {
    expect(mayBeKey(other)).toBe(false);
  }
  // Also where its certificate stands before it in one file.
  expect(saidOf("-----BEGIN CERTIFICATE-----\n-----BEGIN PRIVATE KEY-----")).toBe(words.privateKey);
  for (const json of ['{"entityID": "a"}', '[{"a": 1}]', "[ [1] ]"]) {
    expect(saidOf(json)).toBe(words.json);
  }
  expect(saidOf(" \n")).toBe(words.nothing);
});

test("metadata and links are asked for, a link with https:// where it has no scheme", () => {
  expect(askedOf(" <EntityDescriptor/> ")).toEqual({ text: "<EntityDescriptor/>" });
  // A DOCTYPE that is no web page's is for the API to refuse.
  expect(askedOf("<!DOCTYPE a []><a/>")).toEqual({ text: "<!DOCTYPE a []><a/>" });
  expect(askedOf("app.example.com/metadata")).toEqual({
    address: "https://app.example.com/metadata",
  });
  expect(askedOf("http://app.example.com/m")).toEqual({ address: "http://app.example.com/m" });
  expect(askedOf("[2001:db8::1]/m")).toEqual({ address: "https://[2001:db8::1]/m" });
  expect(askedOf("localhost:8080/m")).toEqual({ address: "http://localhost:8080/m" });
  expect(askedOf("http://intranet/m")).toEqual({ address: "http://intranet/m" });
  // Metadata with a certificate in lines inside, as some apps write it.
  const inside = "<a>-----BEGIN CERTIFICATE-----\nMIIB\n-----END CERTIFICATE-----</a>";
  expect(askedOf(inside)).toEqual({ text: inside });
});

test("one word is not made into a link", () => {
  for (const one of ["handbook", "intranet:8080/metadata", "my app", "metadata/app.xml"]) {
    expect(saidOf(one)).toBe(words.noLink);
  }
});

test("a link whose page has a DOCTYPE is said to give a web page", async () => {
  const doctype = "It has a DOCTYPE, which nothing in SAML needs.";
  const api = (field: string) =>
    ({
      post: () =>
        Promise.reject({
          code: "request_wrong",
          title: "The request cannot be taken as it is",
          faults: [{ field, code: "value_wrong", detail: doctype, fix: "Open it." }],
        }),
    }) as unknown as ReturnType<typeof useApi>;
  const title = async (field: string, pasted: string) =>
    readTheirs(api(field), pasted).catch((thrown: ProblemError) => thrown.problem.title);
  expect(await title("address", "app.example.com/metadata")).toBe(words.linksWebPage);
  expect(await title("text", "<!DOCTYPE a []><a/>")).toBe(doctype);
});
