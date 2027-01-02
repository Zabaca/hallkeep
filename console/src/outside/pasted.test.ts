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

/** Of openssl's, for sso.example.com, the key thrown away. In lines of 64 or of 76 one line of it reads like a key. */
const REAL = [
  "MIIBozCCAUqgAwIBAgIUbQ5tq5V5FSiaKgKqdzbr8q3Kpt8wCgYIKoZIzj0EAwIwODEcMBoGA1UECgwTYWFhYWFhYWFhYWFhYWFhYWFhYTEYMBYGA1UEAwwPc3NvLmV4YW1wbGUuY29tMB4XDTI3MDEwMjEyMjk0OVoXDTI3MTIwOTEyMjk0OVowODEcMBoGA1UECgwTYWFhYWFhYWFhYWFhYWFhYWFhYTEYMBYGA1UEAwwPc3NvLmV4YW1wbGUuY29tMFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEtor04Idr9AJwDWinmi95qgwEzzQtPSpjSKqq4JBPncN44sUE/ELaHypDEtk6gorVf0lhcUbF7nZGmUqoYg3OnaMyMDAwHQYDVR0OBBYEFFU0ZCbfjDOyOB8f7nltT4nt49OzMA8GA1UdEwEB/wQFMAMBAf8wCgYIKoZIzj0EAwIDRwAwRAIgIRcSGfaWO84LYJfu223PxDw0uIOtq0Bc68kf7TCqLr4CIAbWGSyuDyHiL5o5pk1T5NaYmVXv/GHJHd8HeuyhYVGL",
  "MIIBizCCATKgAwIBAgIUPDFrrNBMuUzD22JfSNTU59Duz9YwCgYIKoZIzj0EAwIwLDEQMA4GA1UECgwHYWFhYWFhYTEYMBYGA1UEAwwPc3NvLmV4YW1wbGUuY29tMB4XDTI3MDEwMjEyMjk1NVoXDTI4MDIyNzEyMjk1NVowLDEQMA4GA1UECgwHYWFhYWFhYTEYMBYGA1UEAwwPc3NvLmV4YW1wbGUuY29tMFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEDUihfuxzV8BxGai6eLfFz+8W4LJg9AnC+4Yivxp1XcMGMV/IItKxcXelNoUpVJvPv27NqrvlWhNtRiodDo49UKMyMDAwHQYDVR0OBBYEFMDfsaFsTzRgGGOO76vzERp+VJ75MA8GA1UdEwEB/wQFMAMBAf8wCgYIKoZIzj0EAwIDRwAwRAIfT+v93FqYdLc+mOzo+Q/0K5d+nq5N+bwAwBvkl45ACQIhAK50eWhyQDhJqDFDk3li/L0KjJCCyRgZ6ZVt1i+AS+GT",
];

test("a real certificate in metadata is taken however its lines are broken", () => {
  const xml = (letters: string) => `<a><ds:X509Certificate>${letters}</ds:X509Certificate></a>`;
  for (const real of REAL) {
    for (const width of [64, 76, 10_000]) {
      const lines = real.match(new RegExp(`.{1,${width}}`, "g")) ?? [];
      for (const letters of [
        `\n${lines.join("\n")}\n`,
        lines.join("\r\n            "),
        lines.join("&#13;\n"),
        lines.join("&#xD;\n"),
        `<![CDATA[${lines.join("\n")}]]>`,
      ]) {
        expect(metadataIn(xml(letters))).toEqual({ text: xml(letters) });
      }
      // A key that is set off in the same ways is told all the same.
      for (const key of keys) {
        for (const form of [
          xml(`<![CDATA[${bare(key)}]]>`),
          xml(bare(key).replaceAll("\n", "&#13;\n")),
          `<a><![CDATA[${bare(key)}]]></a>`,
          xml(`${lines.join("\n")}\n${bare(key)}`),
        ]) {
          expect(refused(() => metadataIn(form))).toBeDefined();
        }
      }
    }
  }
});

test("a key that says nothing of what it is gets into no field of one line", () => {
  const openssh = `b3BlbnNzaC1rZXktdjEAAAAABG5vbmUAAAAEbm9uZQ${"AAAA".repeat(20)}`;
  const sealed = "xK8+1/Zb".repeat(20);
  for (const form of [
    openssh,
    `Proc-Type: 4,ENCRYPTEDDEK-Info: AES-256-CBC,0A1B${sealed}`,
    sealed,
    `-----BEGIN CERTIFICATE-----${bare(keys[1] ?? "").replaceAll("\n", "")}-----END CERTIFICATE-----`,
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
    "https://sso.example.com:8443/realms/northwinddental/protocol/saml",
    "https://sso/realms/northwinddental/protocol/saml/and/so/on",
    "3f786850e387550fdab836ed7e6dc881de23001b",
  ]) {
    expect(mayBeKey(name)).toBe(false);
  }
});

test("a key behind an address, or in its path, gets into no field either", () => {
  const sealed = "xK8+1/Zb".repeat(20);
  for (const key of [...keys.map((key) => bare(key).replaceAll("\n", "")), sealed]) {
    for (const before of [
      "https://",
      "https://sso.example.com/",
      "https://sso.example.com/saml/",
    ]) {
      for (const form of [`${before}${key}`, `${before}${encodeURIComponent(key)}`]) {
        expect([form, mayBeKey(form)]).toEqual([form, true]);
        expect(refused(() => typedIn(form))).toBeDefined();
        expect(refused(() => metadataIn(form))).toBeDefined();
      }
    }
  }
  // Of a key under a password, a piece in which no letter is one that no address has.
  expect(mayBeKey(`https://sso.example.com/${`${"xK81Zb".repeat(6)}/`.repeat(3)}`)).toBe(true);
  const whole = bare(keys[0] ?? "").replaceAll("\n", "");
  expect(mayBeKey(`https://sso.example.com/?key=${whole}`)).toBe(true);
  for (const link of [
    `https://sso.example.com/${"northwind/dental/of/many/places/".repeat(6)}saml`,
    `https://sso.example.com/${"Northwind/exk1fcia6d6EMsf331d8/".repeat(6)}saml`,
    `https://sso.example.com/${"3f786850e387550fdab836ed7e6dc881de23001b".repeat(3)}/saml`,
    `https://sso.example.com/saml?app=${"xK81Zb".repeat(30)}`,
    `https://sso.example.com/saml/${"xK81Zb".repeat(7)}`,
    // Ids that read almost like the beginning of one.
    `https://sso.example.com/idp?token=MEwCxy${"Zb81".repeat(10)}`,
    "https://sso.example.com/idp?token=N3MH8G4rCijTBAayuSac8mfW1uULJERaxpN2gChZnWvabcdef",
    "https://sso.example.com/clients/MEwGzgaeDgtQcFQi5gPpnaWv/and/more/words/after/it",
    "https://login.example.com/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e/federationmetadata/2007-06/federationmetadata.xml?appid=0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
  ]) {
    expect([link, mayBeKey(link)]).toEqual([link, false]);
    expect(metadataIn(link)).toEqual({ address: link });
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
