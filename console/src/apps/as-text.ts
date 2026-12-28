/*
 * An app as the commands that make it and as a part of a configuration file, for "Copy as". The file,
 * planned again as it stands, changes nothing.
 */

export interface Given {
  /** A group by its short name, or a person by their id, which a file takes as well. */
  to: { group: string } | { person: string };
  role: string | null;
}

export interface AsText {
  name: string;
  title: string;
  enabled: boolean;
  launch_address: string | null;
  public: boolean;
  redirect_addresses: readonly string[];
  logout_addresses: readonly string[];
  pkce_required: boolean;
  groups_in_id_token: boolean;
  profile_in_id_token: boolean;
  offline_access: boolean;
  outlasts_sign_out: boolean;
  tell_sign_out_address: string | null;
  needs_full_name: boolean;
  front:
    | { host: string; proxy_networks: readonly string[]; refuse_sent_headers: boolean }
    | undefined;
  /** All of them, or undefined when not all were read: a list in a file is the whole list. */
  roles: readonly { name: string; title: string }[] | undefined;
  access: readonly Given[] | undefined;
}

/**
 * One word of a command that is there to be copied. Undefined unless a Unix shell and PowerShell both read it as it
 * stands.
 */
export const oneWord = (value: string): string | undefined => {
  if (/^[a-z0-9/._][a-z0-9_./:@+=-]*$/i.test(value)) return value;
  const isTheSame = /^[\p{L}\p{M}\p{N}\x20-\x7e]*$/u.test(value) && !/['"\\!]/.test(value);
  return isTheSame ? `'${value}'` : undefined;
};

/** As TOML reads it as it stands: its strings are those of JSON. */
const toml = (value: string): string => JSON.stringify(value);
const list = (values: readonly string[]): string => `[${values.map(toml).join(", ")}]`;

const holder = (to: Given["to"]): string => ("group" in to ? to.group : to.person);

/** Undefined when something in it is not the same to every shell. The file has all of it. */
export const commandOf = (app: AsText): string | undefined => {
  let isWhole = true;
  const shell = (value: string): string => {
    const word = oneWord(value);
    isWhole &&= word !== undefined;
    return word ?? "";
  };
  const lines = [`hallkeep app add ${app.name} --title ${shell(app.title)}`];
  for (const address of app.redirect_addresses) lines.push(`--redirect ${shell(address)}`);
  for (const address of app.logout_addresses) lines.push(`--logout ${shell(address)}`);
  if (app.launch_address !== null) lines.push(`--launch ${shell(app.launch_address)}`);
  if (app.public) lines.push("--public");
  if (!app.pkce_required) lines.push("--no-pkce");
  if (app.groups_in_id_token) lines.push("--groups-in-id-token");
  if (app.profile_in_id_token) lines.push("--profile-in-id-token");
  if (app.offline_access) lines.push("--offline-access");
  if (app.outlasts_sign_out) lines.push("--outlasts-sign-out");
  if (app.needs_full_name) lines.push("--needs-full-name");
  if (app.tell_sign_out_address !== null) {
    lines.push(`--tell-sign-out ${shell(app.tell_sign_out_address)}`);
  }
  const commands = [lines.join(" \\\n  ")];
  if (app.front !== undefined) {
    const { host, proxy_networks, refuse_sent_headers } = app.front;
    const check = [`hallkeep front-check add ${app.name} --host ${shell(host)}`];
    for (const network of proxy_networks) check.push(`--network ${shell(network)}`);
    if (!refuse_sent_headers) check.push("--allow-sent-headers");
    commands.push(check.join(" \\\n  "));
  }
  for (const role of app.roles ?? []) {
    commands.push(`hallkeep app-role add ${app.name} ${role.name} --title ${shell(role.title)}`);
  }
  for (const { to, role } of app.access ?? []) {
    const who = "group" in to ? `--group ${to.group}` : `--person ${to.person}`;
    const as = role === null ? "" : ` --role ${role}`;
    commands.push(`hallkeep access grant --app ${app.name} ${who}${as}`);
  }
  if (!app.enabled) commands.push(`hallkeep app change ${app.name} --enabled false`);
  return isWhole ? commands.join("\n") : undefined;
};

export const fileOf = (app: AsText): string => {
  const lines = [`[apps.${app.name}]`, `title = ${toml(app.title)}`];
  if (!app.enabled) lines.push("enabled = false");
  if (app.launch_address !== null) lines.push(`launch_address = ${toml(app.launch_address)}`);
  if (app.public) lines.push("public = true");
  if (app.redirect_addresses.length > 0) {
    lines.push(`redirect_addresses = ${list(app.redirect_addresses)}`);
  }
  if (app.logout_addresses.length > 0) {
    lines.push(`logout_addresses = ${list(app.logout_addresses)}`);
  }
  if (!app.pkce_required) lines.push("pkce_required = false");
  if (app.groups_in_id_token) lines.push("groups_in_id_token = true");
  if (app.profile_in_id_token) lines.push("profile_in_id_token = true");
  if (app.offline_access) lines.push("offline_access = true");
  if (app.outlasts_sign_out) lines.push("outlasts_sign_out = true");
  if (app.needs_full_name) lines.push("needs_full_name = true");
  if (app.tell_sign_out_address !== null) {
    lines.push(`tell_sign_out_address = ${toml(app.tell_sign_out_address)}`);
  }
  if (app.access !== undefined && app.access.length > 0) {
    const given = app.access.map(({ to, role }) =>
      role === null ? toml(holder(to)) : `{ to = ${toml(holder(to))}, role = ${toml(role)} }`,
    );
    lines.push(`access = [${given.join(", ")}]`);
  }
  if (app.roles !== undefined && app.roles.length > 0) {
    lines.push("", `[apps.${app.name}.roles]`);
    for (const role of app.roles) lines.push(`${role.name} = ${toml(role.title)}`);
  }
  if (app.front !== undefined) {
    const { host, proxy_networks, refuse_sent_headers } = app.front;
    lines.push("", `[apps.${app.name}.front_check]`, `host = ${toml(host)}`);
    if (proxy_networks.length > 0) lines.push(`proxy_networks = ${list(proxy_networks)}`);
    if (!refuse_sent_headers) lines.push("refuse_sent_headers = false");
  }
  return lines.join("\n");
};
