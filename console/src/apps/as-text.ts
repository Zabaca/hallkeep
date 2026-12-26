/*
 * An app as the command that makes it and as a part of a configuration file, for "Copy as".
 */

export interface AsText {
  name: string;
  title: string;
  launch_address: string | null;
  public: boolean;
  redirect_addresses: readonly string[];
  logout_addresses: readonly string[];
  pkce_required: boolean;
  groups_in_id_token: boolean;
  offline_access: boolean;
  outlasts_sign_out: boolean;
  tell_sign_out_address: string | null;
  /** The host of its front check, when it has one. */
  host: string | undefined;
  /** The groups that have access, by their short names. */
  groups: readonly string[];
  /** Whether people have access of their own, whom a file names by their address. */
  people: boolean;
}

/** As a shell reads it as it stands. */
const shell = (value: string): string =>
  /^[a-z0-9_./:-]+$/i.test(value) ? value : `'${value.replaceAll("'", `'\\''`)}'`;

/** As TOML reads it as it stands: its strings are those of JSON. */
const toml = (value: string): string => JSON.stringify(value);
const list = (values: readonly string[]): string => `[${values.map(toml).join(", ")}]`;

export const commandOf = (app: AsText): string => {
  const lines = [`hallkeep app add ${app.name} --title ${shell(app.title)}`];
  for (const address of app.redirect_addresses) lines.push(`--redirect ${shell(address)}`);
  for (const address of app.logout_addresses) lines.push(`--logout ${shell(address)}`);
  if (app.launch_address !== null) lines.push(`--launch ${shell(app.launch_address)}`);
  if (app.public) lines.push("--public");
  if (!app.pkce_required) lines.push("--no-pkce");
  if (app.groups_in_id_token) lines.push("--groups-in-id-token");
  if (app.offline_access) lines.push("--offline-access");
  if (app.outlasts_sign_out) lines.push("--outlasts-sign-out");
  if (app.tell_sign_out_address !== null) {
    lines.push(`--tell-sign-out ${shell(app.tell_sign_out_address)}`);
  }
  const commands = [lines.join(" \\\n  ")];
  if (app.host !== undefined) {
    commands.push(`hallkeep front-check add ${app.name} --host ${shell(app.host)}`);
  }
  for (const group of app.groups) {
    commands.push(`hallkeep access grant --app ${app.name} --group ${group}`);
  }
  return commands.join("\n");
};

export const fileOf = (app: AsText): string => {
  const lines = [`[apps.${app.name}]`, `title = ${toml(app.title)}`];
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
  if (app.offline_access) lines.push("offline_access = true");
  if (app.outlasts_sign_out) lines.push("outlasts_sign_out = true");
  if (app.tell_sign_out_address !== null) {
    lines.push(`tell_sign_out_address = ${toml(app.tell_sign_out_address)}`);
  }
  // A list in a file is the whole list, so it is left out when it would not be.
  if (app.people) lines.push('# "access" is left out: people have it too. See "hallkeep export".');
  else if (app.groups.length > 0) lines.push(`access = ${list(app.groups)}`);
  if (app.host !== undefined) {
    lines.push("", `[apps.${app.name}.front_check]`, `host = ${toml(app.host)}`);
  }
  return lines.join("\n");
};
