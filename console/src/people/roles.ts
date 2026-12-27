import type { components } from "../api/schema.ts";

export type Role = components["schemas"]["Role"];

/** From the least to the most: nobody gives, takes or changes a role above their own. */
export const ROLES: readonly Role[] = ["member", "auditor", "helper", "admin", "owner"];

/** The highest role that counts. Someone with none is a member. */
export const rankOf = (roles: readonly Role[]): number =>
  roles.reduce((highest, role) => Math.max(highest, ROLES.indexOf(role)), 0);

/** Whether what concerns someone with these roles is within reach of someone with that one. */
export const inReach = (mine: Role, theirs: readonly Role[]): boolean =>
  rankOf(theirs) <= ROLES.indexOf(mine);
