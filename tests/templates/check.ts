// Says whether every file in templates/apps is good: that it fits templates/schema.json, names its
// sources, asks of Hallkeep nothing that it refuses, and has no address that is not https or made of a
// blank. It goes to no network. scripts/test-templates runs it, and links.ts asks after the links.
import { readdirSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import Ajv from "ajv/dist/2020";

export const root = resolve(import.meta.dir, "../..");
export const apps = join(root, "templates/apps");

const schema = JSON.parse(readFileSync(join(root, "templates/schema.json"), "utf8"));
const fits = new Ajv({ allErrors: true, strict: false }).compile(schema);

// What Hallkeep gives an app, by the names of "settings" in the API. Those for SAML come with stage 4.
const OF_OIDC = [
  "issuer",
  "client_id",
  "client_secret",
  "discovery_address",
  "authorization_address",
  "token_address",
  "userinfo_address",
  "keys_address",
  "sign_out_address",
];
const OF_SAML = [
  "saml_sso_address",
  "saml_issuer",
  "saml_certificate",
  "saml_certificate_base64",
  "saml_metadata_address",
];

// The claims of crates/oidc/src/claims.rs.
const CLAIMS = [
  "iss",
  "sub",
  "aud",
  "exp",
  "iat",
  "auth_time",
  "nonce",
  "acr",
  "amr",
  "at_hash",
  "sid",
  "name",
  "email",
  "email_verified",
  "groups",
  "roles",
  "organization",
];

const BLANK = /\{([a-z][a-z0-9_]*)\}/g;

type Json = any;

/** Every text in a value, with where it stands. */
const texts = (value: Json, at = ""): [string, string][] => {
  if (typeof value === "string") return [[at, value]];
  if (value === null || typeof value !== "object") return [];
  return Object.entries(value).flatMap(([key, one]) => texts(one, `${at}/${key}`));
};

/** Names that only look like addresses: what SAML calls its attributes. */
const isName = (at: string) => /\/attributes\/\d+\/name$/.test(at);

/** A name of WebFinger that any text may say, since an app asks for it letter for letter. */
const ISSUER_REL = "http://openid.net/specs/connect/1.0/issuer";

/** Where a text has to be an address and nothing else. */
const isAddress = (at: string) =>
  /\/(redirect_addresses|logout_addresses|add\/addresses)\/\d+$|\/(tell_sign_out|launch|metadata|where\/)_?address$/.test(at);

/** Hallkeep's own values that are a whole address. */
const ADDRESSES = [...OF_OIDC.filter((name) => !name.startsWith("client_")), "saml_sso_address", "saml_metadata_address"];

/** What would make a value in a host name lead to another host. */
const LEADS_AWAY = ["a/b", "a@b", "a?b", "a#b", "a\\b", "a b", "a%2fb"];

/** What would be more than one label of a host name, or only look like one. */
const MORE_THAN_A_LABEL = ["a.b", "a:1", "a%2eb", "\u0430b"];

/** What would make a value in a path lead to another path. */
const LEAVES_THE_PATH = ["a/b", "..", ".", "a?b", "a#b", "a\\b", "a%2fb"];

/** Whether the blank is all of every text that it stands in, such as what an app calls itself. */
const isAlwaysWhole = (file: Json, name: string) =>
  texts(file.connections).every(([, text]) => !text.includes(`{${name}}`) || text === `{${name}}`);

/** Whether the blank is one label of a host name, with more of the name after it. */
const isALabel = (text: string, name: string) => new RegExp(`https://[^/\\s"']*\\{${name}\\}\\.`).test(text);

/** Whether the blank stands in the path of an address that the template begins. */
const inPath = (text: string, name: string) =>
  new RegExp(`https://[^/\\s"']+/[^\\s"']*\\{${name}\\}`).test(text);

/** Whether the blank stands where a host name is: after https:// and before a path, or as a front check's host. */
const inHost = (at: string, text: string, name: string) =>
  new RegExp(`https://[^/\\s"']*\\{${name}\\}`).test(text) || (at.endsWith("/host") && text.includes(`{${name}}`));

export function problems(fileName: string, file: Json): string[] {
  if (!fits(file)) {
    return (fits.errors ?? []).map((e) => `${e.instancePath || "/"} ${e.message} ${JSON.stringify(e.params)}`);
  }
  const found: string[] = [];
  const say = (problem: string) => found.push(problem);
  const f = file as Json;
  if (f.name !== fileName) say(`name is "${f.name}", and the file is in ${fileName}.json`);

  const sources: string[] = f.sources.map((source: Json) => source.id);
  const used = new Set<string>();
  const sections = [f.plan, f.provisioning, ...f.connections, ...(f.notes ?? [])];
  for (const id of [...sections.flatMap((one) => one.from ?? []), ...f.unknown.flatMap((u: Json) => u.looked)]) {
    used.add(id);
    if (!sources.includes(id)) say(`there is no source "${id}"`);
  }
  for (const id of sources) if (!used.has(id)) say(`source "${id}": nothing is from it`);
  if (new Set(sources).size !== sources.length) say("two sources have one id");

  const blanks: string[] = f.blanks.map((blank: Json) => blank.name);
  if (new Set(blanks).size !== blanks.length) say("two blanks have one name");
  const filled = new Set<string>();
  f.connections.forEach((connection: Json, n: number) => {
    const ours = connection.type === "saml" ? OF_SAML : OF_OIDC;
    for (const [at, text] of texts(connection, `/connections/${n}`)) {
      for (const [, name] of text.matchAll(BLANK)) {
        filled.add(name!);
        if (!blanks.includes(name!) && !ours.includes(name!)) say(`${at}: {${name}} is no blank and nothing of Hallkeep's`);
      }
    }
  });
  for (const name of blanks) if (!filled.has(name)) say(`blank "${name}" is used nowhere`);
  for (const { name, example, pattern, several, usual } of f.blanks) {
    if (example.includes("://") && !/^https:\/\/([a-z0-9-]+\.)*example\.(com|org)(:\d+)?(\/|$)/.test(example)) {
      say(`a blank's example has to be at example.com, not ${example}`);
    }
    const stands = texts(f.connections);
    if (pattern !== undefined) {
      const fitting = new RegExp(pattern);
      const letsThrough = (values: string[]) => {
        const lets = values.filter((value) => fitting.test(value));
        if (lets.length > 0) say(`blank "${name}": its pattern lets ${lets.join(", ")} through`);
      };
      if (!fitting.test(example)) say(`blank "${name}": its example does not match its pattern`);
      if (usual !== undefined && !fitting.test(usual)) say(`blank "${name}": its usual value does not match its pattern`);
      if (!isAlwaysWhole(f, name)) letsThrough(LEADS_AWAY);
      if (stands.some(([, text]) => isALabel(text, name))) letsThrough(MORE_THAN_A_LABEL);
      if (stands.some(([, text]) => inPath(text, name))) letsThrough(LEAVES_THE_PATH);
    } else if (stands.some(([at, text]) => inHost(at, text, name))) {
      say(`blank "${name}" stands in a host name, and has no pattern`);
    } else if (stands.some(([, text]) => inPath(text, name))) {
      say(`blank "${name}" stands in a path, and has no pattern`);
    }
    if (several && stands.some(([at, text]) => text.includes(`{${name}}`) && !/\/add\/addresses\/\d+$/.test(at))) {
      say(`blank "${name}" takes several addresses, and so stands among the addresses alone`);
    }
  }

  const whole = [
    ...f.blanks.filter((blank: Json) => blank.example.includes("://")).map((blank: Json) => blank.name),
    ...ADDRESSES,
  ];
  const begins = new RegExp(`^\\{(${whole.join("|")})\\}(?!/|$)`);

  for (const [at, text] of texts(f)) {
    if ((isAddress(at) || at.endsWith("/value") || at.endsWith("/app/entity_id")) && begins.test(text)) {
      say(`${at}: after a whole address comes only / or nothing, not "${text}"`);
    }
    if (/[\u2013\u2014]/.test(text)) say(`${at}: has a long dash`);
    if (!isName(at) && text.replaceAll(ISSUER_REL, "").includes("http://")) say(`${at}: has http:// in it`);
    if (isAddress(at) && !/^(https:\/\/|\{[a-z][a-z0-9_]*\}|[a-z][a-z0-9+.-]*:)/.test(text)) {
      say(`${at}: "${text}" is neither https nor begins with a blank`);
    }
  }

  for (const connection of f.connections) {
    if (connection.type !== "oidc") continue;
    const { add, pkce, scopes, reads, settings, hallkeep } = connection;
    const sends = pkce === "always" || pkce === "setting";
    if (add.pkce_required !== sends) say(`pkce is "${pkce}", so add.pkce_required has to be ${sends}`);
    if (!scopes.includes("openid")) say("scopes have no openid");
    if (add.offline_access && !scopes.includes("offline_access")) say("offline_access is on and not in scopes");
    if (add.public && settings.some((s: Json) => s.value.includes("{client_secret}"))) {
      say("the app is public, and so has no {client_secret}");
    }
    if (hallkeep !== "ready") continue;
    if (!sends && !connection.why) say("the app is added without PKCE, so why has to say it");
    for (const { claim, required } of reads) {
      if (required && !CLAIMS.includes(claim)) say(`Hallkeep sends no "${claim}", so the app is not ready`);
    }
    if (add.redirect_addresses.length === 0) say("a ready app has a redirect address");
    for (const address of [...add.redirect_addresses, ...(add.logout_addresses ?? [])]) {
      if (address.includes("*")) say(`Hallkeep takes no * in an address: ${address}`);
      const scheme = /^([a-z][a-z0-9+.-]*):/.exec(address)?.[1];
      // As crates/config/src/values.rs has it.
      if (scheme && scheme !== "https" && !(scheme.includes(".") && add.public)) {
        say(`Hallkeep takes the scheme ${scheme}: only with a dot in it, and for a public app`);
      }
    }
  }
  return found;
}

/** Every file, read. */
export const templates = (): { name: string; file: Json }[] =>
  readdirSync(apps)
    .sort()
    .map((entry) => {
      if (!entry.endsWith(".json")) throw new Error(`templates/apps/${entry} is not a .json file`);
      return { name: entry.slice(0, -5), file: JSON.parse(readFileSync(join(apps, entry), "utf8")) };
    });

if (import.meta.main) {
  const all = templates();
  let bad = 0;
  for (const { name, file } of all) {
    for (const problem of problems(name, file)) {
      console.error(`templates/apps/${name}.json: ${problem}`);
      bad += 1;
    }
  }
  if (bad > 0 || all.length === 0) {
    console.error(`templates: ${bad} problems in ${all.length} files`);
    process.exit(1);
  }
  console.log(`templates: ${all.length} files are good`);
}
