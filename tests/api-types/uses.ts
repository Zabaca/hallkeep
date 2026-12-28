// What a program does with the answers. Each of these did not compile once.

import type { components, operations } from "./made/api";

type Schemas = components["schemas"];

/** Fields that are always sent are there, null or not. */
export function goOn(list: Schemas["AppListedList"]): string | null {
  return list.next;
}

export function secret(app: Schemas["AppInFull"]): string | null {
  return app.settings?.client_secret ?? null;
}

export function holder(access: Schemas["Access"]): string {
  return access.person?.name ?? access.group?.title ?? "";
}

/** What an entry of the audit log is about can be read without a cast. */
export function about(entry: Schemas["AuditEntry"]): string {
  const { app, to, changes } = entry.details;
  const who = to === undefined ? "" : "person" in to ? to.person.name : "group" in to ? to.group.name : to.name;
  return [entry.kind, app?.name, app?.title, who, changes?.[0]?.field].join(" ");
}

/** Only kinds and permissions that there are. */
export function isOpened(entry: Schemas["AuditEntry"]): boolean {
  // @ts-expect-error there is no such kind
  if (entry.kind === "app_openned") return false;
  return entry.kind === "app_opened";
}

export function mayManage(me: Schemas["MyOrganization"]): boolean {
  // @ts-expect-error there is no such permission
  me.permissions.includes("manage_everything");
  return me.permissions.includes("manage_apps");
}

type Query<Id extends keyof operations> = NonNullable<operations[Id]["parameters"]["query"]>;
export const people: Query<"list_people"> = { ended: true, limit: 200 };

/** The shortest body that adds an app names no default. */
export const app: Schemas["AppToAdd"] = {
  name: "wiki",
  oidc: { redirect_addresses: ["https://wiki.example.com/callback"] },
};

type Headers<Id extends keyof operations, Status extends keyof operations[Id]["responses"]> =
  operations[Id]["responses"][Status] extends { headers: infer Headers } ? Headers : never;
export const version = (headers: Headers<"get_app", 200>): string => headers.ETag;
export const before = (headers: Headers<"add_app", 200>): "true" => headers["Idempotent-Replay"];
export const later = (problem: components["responses"]["Problem"]): number | undefined =>
  problem.headers["Retry-After"];
