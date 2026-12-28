// What the check has to turn away, each tried on a file that is good but for that one thing.
import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { problems, root } from "./check.ts";

type Template = Record<string, any>;

const good = (): Template => ({
  $schema: "../schema.json",
  name: "wiki",
  title: "Wiki",
  plan: { single_sign_on: "free", from: ["docs"] },
  blanks: [
    { name: "app_url", title: "Its address", find: "Where you open it.", example: "https://wiki.example.com" },
  ],
  connections: [
    {
      type: "oidc",
      hallkeep: "ready",
      pkce: "always",
      add: { redirect_addresses: ["{app_url}/callback"], public: false, pkce_required: true },
      where: { text: "Settings > Sign-in." },
      settings: [{ field: "Client ID", value: "{client_id}" }],
      scopes: ["openid", "email"],
      reads: [{ claim: "email", for: "The address.", required: true }],
      from: ["docs"],
    },
  ],
  provisioning: { scim: "unknown" },
  unknown: [],
  sources: [{ id: "docs", url: "https://docs.example.com/sso", read: "2027-01-10" }],
  checked: { kind: "read", date: "2027-01-10", version: null },
});

const after = (change: (file: Template, connection: Template) => void): string => {
  const file = good();
  change(file, file.connections[0]);
  return problems("wiki", file).join("\n");
};

test("the good file is taken", () => {
  expect(problems("wiki", good())).toEqual([]);
});

const refused: [string, RegExp, (file: Template, connection: Template) => void][] = [
  ["a field that the schema does not have", /additional properties/, (file) => (file.logo = "wiki.png")],
  ["a file without sources", /sources/, (file) => delete file.sources],
  ["another name than the file's", /is in wiki\.json/, (file) => (file.name = "blog")],
  ["a section from a source that is not there", /no source "blog"/, (_, c) => (c.from = ["blog"])],
  [
    "a source that nothing comes from",
    /nothing is from it/,
    (file) => file.sources.push({ id: "more", url: "https://example.com/", read: "2027-01-10" }),
  ],
  ["a paid plan that is not named", /needs/, (file) => (file.plan.single_sign_on = "paid")],
  ["a source over http", /sources\/0\/url/, (file) => (file.sources[0].url = "http://docs.example.com/")],
  [
    "a redirect address over http",
    /http:\/\//,
    (_, c) => (c.add.redirect_addresses = ["http://wiki.example.com/callback"]),
  ],
  [
    "an address that is no address",
    /neither https nor begins with a blank/,
    (_, c) => (c.add.redirect_addresses = ["wiki.example.com/callback"]),
  ],
  ["http in a note", /http:\/\//, (_, c) => (c.where.text = "Open http://wiki/admin.")],
  ["a blank that nobody declared", /\{tenant\}/, (_, c) => (c.where.text = "Open {tenant}.")],
  ["a blank that nothing uses", /"spare" is used nowhere/, (file) =>
    file.blanks.push({ name: "spare", title: "Spare", find: "Nowhere.", example: "x" }),
  ],
  [
    "an example address that is somebody's",
    /example\.com/,
    (file) => (file.blanks[0].example = "https://wiki.northwind.org"),
  ],
  ["PKCE that the app sends and Hallkeep does not ask", /pkce_required/, (_, c) => (c.add.pkce_required = false)],
  ["PKCE asked of an app that may not send it", /pkce_required/, (_, c) => (c.pkce = "unknown")],
  ["an app added without PKCE and no word of why", /why has to say/, (_, c) => {
    c.pkce = "never";
    c.add.pkce_required = false;
  }],
  ["a ready app that waits for a claim nobody sends", /preferred_username/, (_, c) =>
    c.reads.push({ claim: "preferred_username", for: "The login.", required: true }),
  ],
  ["a ready app with a wildcard", /\*/, (_, c) => (c.add.redirect_addresses = ["{app_url}/*"])],
  [
    "a ready app with a scheme that Hallkeep does not take",
    /scheme/,
    (_, c) => (c.add.redirect_addresses = ["{app_url}/callback", "wiki://callback"]),
  ],
  ["scopes without openid", /openid/, (_, c) => (c.scopes = ["email"])],
  ["a refresh token that is not asked for", /offline_access/, (_, c) => (c.add.offline_access = true)],
  ["a secret for an app that has none", /client_secret/, (_, c) => {
    c.add.public = true;
    c.settings.push({ field: "Secret", value: "{client_secret}" });
  }],
  [
    "a whole address that goes on as another host",
    /only \/ or nothing/,
    (_, c) => (c.add.redirect_addresses = ["{app_url}.evil.example.net/login"]),
  ],
  [
    "a whole address that turns into a user name",
    /only \/ or nothing/,
    (_, c) => (c.add.redirect_addresses = ["{app_url}@evil.example.net/login"]),
  ],
  ["a setting that goes on after a whole address", /only \/ or nothing/, (_, c) =>
    c.settings.push({ field: "Issuer", value: "{issuer}.evil.example.net" }),
  ],
  ["a blank in a host without a pattern", /has no pattern/, (file, c) => {
    file.blanks.push({ name: "team", title: "Team", find: "In its address.", example: "northwind" });
    c.add.redirect_addresses = ["https://{team}.example.com/callback"];
  }],
  ["a pattern that lets another host in", /lets a\/b/, (file) => (file.blanks[0].pattern = "^.+$")],
  ["a pattern that is not anchored", /pattern/, (file) => (file.blanks[0].pattern = "[a-z]+")],
  ["an example that its own pattern refuses", /does not match/, (file) => (file.blanks[0].pattern = "^[a-z]+$")],
  ["not ready without saying why", /why/, (_, c) => (c.hallkeep = "no")],
  ["an em dash", /dash/, (file) => (file.title = "Wiki \u2014 the best")],
];

for (const [what, said, change] of refused) {
  test(`refused: ${what}`, () => {
    expect(after(change)).toMatch(said);
  });
}

const saml = (): Template => ({
  type: "saml",
  hallkeep: "ready",
  add: {
    id: "{app_url}/saml",
    addresses: ["{app_url}/saml/acs"],
    naming: { format: "email", from: "address" },
    attributes: [{ name: "http://schemas.example.com/claims/email", from: "address" }],
  },
  where: { text: "Settings." },
  settings: [{ field: "Certificate", value: "{saml_certificate_base64}" }],
  from: ["docs"],
});

test("a SAML name that looks like an address is a name", () => {
  const file = good();
  file.connections.push(saml());
  expect(problems("wiki", file)).toEqual([]);
});

const refusedOfSaml: [string, RegExp, (file: Template, saml: Template) => void][] = [
  ["a ready app that says nothing of what Hallkeep is told", /add/, (_, c) => delete c.add],
  ["a ready app without an attribute", /fewer than 1/, (_, c) => (c.add.attributes = [])],
  ["groups told to an app unasked", /allowed values/, (_, c) => (c.add.attributes[0].from = "groups")],
  ["roles told to an app unasked", /allowed values/, (_, c) => (c.add.attributes[0].from = "roles")],
  ["an answer signed in part", /additional properties/, (_, c) => (c.add.signed = "answer")],
  ["a way past what Hallkeep checks", /additional properties/, (_, c) => (c.add.answers_anyway = true)],
  ["not ready without saying why", /why/, (_, c) => (c.hallkeep = "no")],
  ["an address over http", /http:\/\//, (_, c) => (c.add.addresses = ["http://wiki.example.com/acs"])],
  [
    "an address that is no address",
    /neither https nor begins with a blank/,
    (_, c) => (c.add.addresses = ["wiki.example.com/acs"]),
  ],
  [
    "a whole address that goes on as another host",
    /only \/ or nothing/,
    (_, c) => (c.add.addresses = ["{app_url}.evil.example.net/acs"]),
  ],
  ["a label of a host that can hold a dot", /lets a\.b/, (file, c) => {
    file.blanks.push({ name: "team", title: "Team", find: "In it.", example: "northwind", pattern: "^[a-z.]+$" });
    c.add.addresses = ["https://{team}.example.com/acs"];
  }],
  ["a blank in a path without a pattern", /in a path, and has no pattern/, (file, c) => {
    file.blanks.push({ name: "team", title: "Team", find: "In it.", example: "northwind" });
    c.add.addresses = ["https://example.com/orgs/{team}/acs"];
  }],
  ["a blank in a path that can leave it", /lets \.\./, (file, c) => {
    file.blanks.push({ name: "team", title: "Team", find: "In it.", example: "northwind", pattern: "^[a-z.]+$" });
    c.add.addresses = ["https://example.com/orgs/{team}/acs"];
  }],
  ["several addresses where one goes", /among the addresses alone/, (file, c) => {
    file.blanks.push({ name: "more", title: "More", find: "In it.", example: "x", several: true });
    c.add.id = "{more}";
  }],
];

for (const [what, said, change] of refusedOfSaml) {
  test(`refused of SAML: ${what}`, () => {
    const file = good();
    const connection = saml();
    change(file, connection);
    file.connections.push(connection);
    expect(problems("wiki", file).join("\n")).toMatch(said);
  });
}

test("a blank in a host with a pattern is taken", () => {
  const file = good();
  file.blanks.push({ name: "team", title: "Team", find: "In its address.", example: "northwind", pattern: "^[a-z-]+$" });
  file.connections[0].add.redirect_addresses.push("https://{team}.example.com/callback");
  expect(problems("wiki", file)).toEqual([]);
});

test("the name by which WebFinger calls an issuer may be said", () => {
  const file = good();
  file.connections[0].settings[0].note = "One link with rel http://openid.net/specs/connect/1.0/issuer.";
  expect(problems("wiki", file)).toEqual([]);
});

test("a template asks of Hallkeep only what the API takes when an app is added", () => {
  const read = (path: string) => JSON.parse(readFileSync(join(root, path), "utf8"));
  const api = Object.keys(read("docs/api/openapi.json").components.schemas.OidcToAdd.properties);
  const ours = Object.keys(read("templates/schema.json").$defs.oidc.properties.add.properties);
  expect(ours.filter((field) => !api.includes(field))).toEqual([]);
  // For SAML the same, but for the page where signing in begins, which every app has.
  const saml = Object.keys(read("docs/api/openapi.json").components.schemas.SamlToAdd.properties);
  const told = Object.keys(read("templates/schema.json").$defs.saml.properties.add.properties);
  expect(told.filter((field) => !saml.includes(field) && field !== "launch_address")).toEqual([]);
});
