import { byName } from "../lib/by-name.ts";
import { agentsOf, askersOf, type Departure } from "./departure.ts";
import type { words } from "./Leaving.words.ts";
import { words as shared } from "./shared.words.ts";

/** What the end of one membership does, in a line each, and how much of each there is. */
export const endingOf = (report: Departure, organization: string, text: typeof words.them.once) => {
  const titled = (apps: Departure["apps"]) =>
    byName(apps, (app) => app.title).map((app) => app.title);
  const apps = titled(report.apps.filter((app) => app.access.length > 0));
  const theirs = titled(report.apps.filter((app) => app.account === "stays"));
  const closes = titled(report.apps.filter((app) => app.account === "being_closed"));
  const asks = titled(report.apps.filter((app) => app.account === "waits_for_person"));
  const groups = report.groups.map((group) => group.title);
  const roles = report.roles.filter((role) => role !== "member").map((role) => shared.roles[role]);
  const agents = agentsOf(report);
  const asked = report.requests.length;
  const sent = report.invitations.length;
  const lines = [
    text.membership(organization),
    ...(groups.length === 0 ? [] : [text.groups(groups.length, shared.list(groups))]),
    report.unread.includes("access")
      ? text.appsUnread
      : apps.length === 0
        ? text.noApps
        : text.apps(apps.length, shared.list(apps)),
    text.signIns,
    ...(closes.length === 0 ? [] : [text.closes(shared.list(closes))]),
    ...(asks.length === 0 ? [] : [text.asks(shared.list(asks), report.roles.includes("owner"))]),
    ...(theirs.length === 0 ? [] : [text.keeps(shared.list(theirs))]),
    ...(roles.length === 0 ? [] : [text.roles(shared.list(roles))]),
    ...(agents.length === 0 ? [] : [text.keys(shared.list(agents))]),
    ...(asked === 0 ? [] : [text.requests(asked, shared.list(askersOf(report)))]),
    ...(sent === 0 ? [] : [text.invitations(sent)]),
  ];
  const counts = {
    apps: apps.length,
    groups: groups.length,
    roles: roles.length,
    keys: report.keys.length,
    invitations: sent,
  };
  return { lines, counts, agents };
};

/** Whether there can be an account that somebody has to remove by hand: not where Hallkeep closes each, or asks. */
export const leavesByHand = (report: Departure): boolean =>
  report.apps.length === 0 ||
  report.apps.some((app) => !["being_closed", "waits_for_person", "stays"].includes(app.account));

/** The files that name them, by whether what is in effect does. */
export const filesOf = (report: Departure, inEffect: boolean): string[] =>
  report.files.filter((file) => file.in_effect === inEffect).map((file) => file.file);

/** The logins that are on and rest on something that they put there, or those of which nobody knows who set them up. */
export const loginsOf = (report: Departure, byThem: boolean): string[] =>
  report.logins
    .filter((one) => (one.server === null || isTheirs(one.server)) === byThem)
    .map((one) => one.title);

const isTheirs = (server: { set_up: string; client_set: string }): boolean =>
  server.set_up === "by_them" || server.client_set === "by_them";

/** A day and a time of day as typed, as one moment in the viewer's zone. */
export const momentOf = (day: string, clock: string): string =>
  new Date(`${day}T${clock}`).toISOString();
