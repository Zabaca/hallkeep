import { expect, test } from "bun:test";
import { generateKeyPairSync } from "node:crypto";
import { ProblemError } from "../lib/problem.ts";
import { certificateIn, mayBeKey, metadataIn, typedIn } from "./pasted.ts";

/** What is said when it is refused, and nothing when it would be sent. */
const refused = (made: () => unknown): string | undefined => {
  try {
    made();
  } catch (thrown) {
    if (!(thrown instanceof ProblemError)) throw thrown;
    const { title, detail, fix } = thrown.problem;
    return `${title} ${detail} ${fix}`;
  }
  return undefined;
};

const rsa = generateKeyPairSync("rsa", { modulusLength: 2048 }).privateKey;
const ec = generateKeyPairSync("ec", { namedCurve: "P-256" }).privateKey;
const ed = generateKeyPairSync("ed25519").privateKey;
const sealed = { cipher: "aes-256-cbc", passphrase: "x" };
const keys = [
  rsa.export({ type: "pkcs1", format: "pem" }),
  rsa.export({ type: "pkcs8", format: "pem" }),
  rsa.export({ type: "pkcs8", format: "pem", ...sealed }),
  ec.export({ type: "sec1", format: "pem" }),
  ec.export({ type: "pkcs8", format: "pem" }),
  ed.export({ type: "pkcs8", format: "pem" }),
].map(String);

/** A certificate of nobody's, as `openssl req -x509` makes one. */
const DER = `MIIBezCCASGgAwIBAgIUM8kLZ1l0hJ0k2v4n0m6kq3XyPzAwCgYIKoZIzj0EAwIwEzERMA8GA1UEAwwI
bm9ib2R5LmEwHhcNMjcwMTAxMDAwMDAwWhcNMjgwMTAxMDAwMDAwWjATMREwDwYD`;
const certificate = `-----BEGIN CERTIFICATE-----\n${DER}\n-----END CERTIFICATE-----`;
const bare = (pem: string) => pem.replace(/-----[^-]+-----/g, "").trim();

test("a private key goes nowhere from any field, in whatever form it is pasted", () => {
  for (const key of keys) {
    const inLines = key.trim().split("\n");
    const forms = [
      key,
      key.toLowerCase().replace(/begin|end/g, (word) => word.toUpperCase()),
      key.replaceAll("\n", ""),
      key.replaceAll("\n", "\r\n"),
      // Without its first line, without its last, and without both.
      inLines.slice(1).join("\n"),
      inLines.slice(0, -1).join("\n"),
      bare(key),
      bare(key).replaceAll("\n", ""),
      // In one file with the certificate, before it and after it.
      `${key}${certificate}`,
      `${certificate}\n${key}`,
      // Called a certificate by whoever copied it.
      `-----BEGIN CERTIFICATE-----\n${bare(key)}\n-----END CERTIFICATE-----`,
      `${certificate}\n-----BEGIN CERTIFICATE-----\n${bare(key)}\n-----END CERTIFICATE-----`,
    ];
    for (const form of forms) {
      const line = bare(key).split("\n")[0] ?? "";
      for (const look of [certificateIn, metadataIn, typedIn]) {
        const said = refused(() => look(form));
        expect([look.name, form, said !== undefined]).toEqual([look.name, form, true]);
        expect(said).not.toContain(line);
      }
      expect(mayBeKey(form)).toBe(true);
    }
  }
  for (const other of [
    "PuTTY-User-Key-File-3: ssh-ed25519",
    "<RSAKeyValue><Modulus>AA</Modulus><D>AA</D></RSAKeyValue>",
    '{"kty":"RSA","d":"AA"}',
    "https://sso.example.com/?key=-----BEGIN%20PRIVATE%20KEY-----",
  ]) {
    expect(refused(() => certificateIn(other))).toBeDefined();
    expect(refused(() => metadataIn(other))).toBeDefined();
  }
});

test("of a certificate its own lines go, and nothing that stood beside them", () => {
  expect(certificateIn(` ${certificate}\n`)).toBe(certificate);
  expect(certificateIn(`subject=CN = sso\n${certificate}\nsomething else`)).toBe(certificate);
  expect(certificateIn(`\n${DER}\n`)).toBe(DER);
  for (const other of ["AB:CD", "sso.example.com", "-----BEGIN CERTIFICATE-----", "é"]) {
    expect(refused(() => certificateIn(other))).toContain("This is not a certificate");
  }
});

test("metadata and links go as they are, and so do names", () => {
  const xml = `<EntityDescriptor><X509Certificate>${DER}</X509Certificate></EntityDescriptor>`;
  expect(metadataIn(` ${xml}\n`)).toEqual({ text: xml });
  const link = "https://login.example.com/metadata?app=Mb1a2c3d-0000-4000-8000-000000000000";
  expect(metadataIn(link)).toEqual({ address: link });
  for (const other of ["sso example", certificate, "MIIE"]) {
    expect(refused(() => metadataIn(other))).toContain("neither a link nor metadata");
  }
  for (const name of [
    "https://sts.example.net/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e/",
    "urn:example:sso",
    "http://www.example.com/exk1fcia6d6EMsf331d8",
  ]) {
    expect(typedIn(name)).toBe(name);
  }
});
