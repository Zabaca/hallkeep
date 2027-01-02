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

const long = (bytes: number[]) => [0x30, 0x82, bytes.length >> 8, bytes.length & 0xff, ...bytes];
/** What begins and ends as a certificate does, of some length. In base64 it ends in none, one or two equals signs. */
const made = (more: number) => {
  const inner = [
    0xa0,
    3,
    2,
    1,
    2,
    ...Array.from({ length: 300 + more }, (_, at) => (at * 7) % 256),
  ];
  const der = Buffer.from(long([...long(inner), 0x03, 1, 0])).toString("base64");
  return (der.match(/.{1,64}/g) ?? []).join("\n");
};
const DER = made(0);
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

test("a bare key beside a bare certificate goes nowhere, however long the certificate is", () => {
  for (const more of [0, 1, 2, 3, 4, 5]) {
    expect(certificateIn(made(more))).toBe(made(more));
    for (const key of keys) {
      for (const form of [`${made(more)}\n${bare(key)}`, `${bare(key)}\n${made(more)}`]) {
        expect(refused(() => certificateIn(form))).toContain("not sent it anywhere");
      }
    }
  }
});

test("a key that stands in metadata, or after it, goes nowhere", () => {
  const xml = (letters: string) =>
    `<md:EntityDescriptor><ds:X509Certificate>${letters}</ds:X509Certificate></md:EntityDescriptor>`;
  expect(metadataIn(xml(`\n${DER}\n`))).toEqual({ text: xml(`\n${DER}\n`) });
  for (const key of keys) {
    // Without its first line, of one that has more.
    const rest = bare(key).split("\n").slice(1).join("\n") || bare(key);
    for (const form of [
      xml(bare(key)),
      xml(`${DER}\n${bare(key)}`),
      xml(`${DER}${bare(key)}`),
      xml(rest),
      `${xml(DER)}\n${bare(key)}`,
      `${xml(DER)}<!-- ${bare(key)} -->`,
      `${xml(DER)}\n${rest}`,
    ]) {
      expect(refused(() => metadataIn(form))).toContain("Hallkeep has not sent it anywhere");
      expect(mayBeKey(form)).toBe(true);
    }
  }
  // Another long text in it is no key: a signature, or the numbers of a public one.
  for (const other of ["MzR2", "TWFu"]) {
    const signed = `<a><ds:SignatureValue>${other.repeat(40)}</ds:SignatureValue></a>`;
    expect(metadataIn(signed)).toEqual({ text: signed });
  }
});

test("a key that says nothing of what it is gets into no field of one line", () => {
  const openssh = `b3BlbnNzaC1rZXktdjEAAAAABG5vbmUAAAAEbm9uZQ${"AAAA".repeat(20)}`;
  const sealed = "xK8+1/Zb".repeat(20);
  for (const form of [
    openssh,
    `Proc-Type: 4,ENCRYPTEDDEK-Info: AES-256-CBC,0A1B${sealed}`,
    sealed,
    `${sealed}==`,
    bare(keys[0] ?? "")
      .split("\n")
      .slice(3, 9)
      .join(""),
  ]) {
    expect(mayBeKey(form)).toBe(true);
    expect(refused(() => typedIn(form))).toBeDefined();
  }
  // In a comment of a file, where nothing else would tell it.
  for (const form of [
    openssh,
    `DEK-Info: AES-256-CBC,0A1B\n\n${sealed}`,
    `Proc-Type: 4\n${sealed}`,
  ]) {
    expect(refused(() => metadataIn(`<a><!-- ${form} --></a>`))).toBeDefined();
  }
  expect(mayBeKey(`key = ${bare(keys[0] ?? "").slice(0, 60)}; rest of a line`)).toBe(true);
  for (const name of [
    "Northwind Dental and everybody who works for it in any of its many places",
    "https://sso.example.com/app/template/exk1fcia6d6EMsf331d8/sso/saml/and/more/after/it/yes",
    "http://schemas.xmlsoap.org/ws/2005/05/identity/claims/emailaddress",
    "urn:oid:0.9.2342.19200300.100.1.3",
  ]) {
    expect(mayBeKey(name)).toBe(false);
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
