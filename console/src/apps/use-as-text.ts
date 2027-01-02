import type { Answer } from "../api/client.ts";
import { type Read, useList } from "../api/read.ts";
import { type AsText, commandOf, fileOf } from "./as-text.ts";
import type { OidcApp } from "./oidc.ts";

type Check = Answer<"get", "/apps/{app}/front-check">;

/** The commands and the file of an app, once all that goes into them was read. */
export const useAsText = (app: OidcApp, front: Read<Check> | undefined) => {
  const access = useList("/access", {}, { app: app.id });
  const roles = useList("/apps/{app}/roles", { app: app.id });
  if (access.load.state !== "ready" || roles.load.state !== "ready") return undefined;
  if (front !== undefined && front.load.state !== "ready") return undefined;
  const text: AsText = {
    ...app.oidc,
    name: app.name,
    title: app.title,
    enabled: app.enabled,
    launch_address: app.launch_address,
    needs_full_name: app.needs_full_name,
    front: front?.load.state === "ready" ? front.load.value : undefined,
    roles: roles.more === undefined ? roles.load.value : undefined,
    access:
      access.more === undefined
        ? access.load.value.map(({ group, person, role }) => ({
            to: group === null ? { person: person?.id ?? "" } : { group: group.name },
            role,
          }))
        : undefined,
  };
  const command = commandOf(text);
  return { command, file: fileOf(text), noCommand: command === undefined };
};
