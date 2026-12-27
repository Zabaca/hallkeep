// An app that uses node-saml and allows for no difference between clocks. It takes every answer and
// reads what went in, and takes no altered copy and none for another certificate.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { SAML } from "@node-saml/node-saml";

const read = (name) => readFileSync(`/documents/${name}`);
const about = JSON.parse(read("cases.json"));
const [own, another] = ["certificate.pem", "another.pem"].map((name) => read(name).toString());

const app = (one, idpCert) =>
  new SAML({
    callbackUrl: about.address,
    entryPoint: about.sign_in,
    issuer: about.app,
    audience: about.app,
    idpIssuer: about.issuer,
    idpCert,
    wantAuthnResponseSigned: one.answer,
    wantAssertionsSigned: one.assertion,
    acceptedClockSkewMs: 0,
  });
const answer = (one, name, certificate) =>
  app(one, certificate).validatePostResponseAsync({ SAMLResponse: read(name).toString("base64") });

let taken = 0;
let refused = 0;
for (const one of about.cases) {
  if (one.name === null) {
    // It takes "nobody is signed in" for an answer, about nobody.
    const { profile } = await answer(one, `${one.file}.xml`, own).catch(() => ({ profile: null }));
    assert.equal(profile, null, one.file);
    continue;
  }
  const { profile } = await answer(one, `${one.file}.xml`, own).catch((why) => {
    throw new Error(`${one.file} was refused: ${why.message}\n${JSON.stringify(one)}`);
  });
  assert.equal(profile.nameID, one.name, one.file);
  // One value is no list here.
  const said = Object.entries(one.said).map(([name, all]) => [name, all.length > 1 ? all : all[0]]);
  assert.deepEqual({ ...profile.attributes }, Object.fromEntries(said), one.file);
  taken += 1;
  for (const [name, certificate] of [
    [`${one.file}.altered.xml`, own],
    [`${one.file}.xml`, another],
  ]) {
    await assert.rejects(answer(one, name, certificate), /signature/i, name);
    refused += 1;
  }
}
assert(taken > 300 && refused === taken * 2);
const { version } = JSON.parse(readFileSync("node_modules/@node-saml/node-saml/package.json"));
console.log(`node-saml ${version}: took ${taken} answers, read them back, and refused ${refused}`);
