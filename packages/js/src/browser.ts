// What a page may know of a sign-in: everything but the tokens.

import type { Organization, Person, Present } from "./person.ts";

/** Somebody at one organization, as a page is told. */
export interface Visitor<Role extends string = string> {
  person: Person;
  organization: Organization;
  roles: Role[];
}

/** What the server hands to a page, and what `/auth/me` answers. It is plain data, for JSON. */
export interface ForBrowser<Role extends string = string> {
  /** Null for whoever is not signed in. */
  visitor: Visitor<Role> | null;
  /** The roles that the app named, so that asking for another is an error in the page too. */
  named: readonly Role[];
  /** Where the routes of the library are. */
  base: string;
}

/** Takes each part by its name, so that nothing goes along that is put into a session later. */
export function forBrowser<Role extends string>(base: string, named: readonly Role[], session: Present<Role> | null): ForBrowser<Role> {
  const visitor = session && { person: session.person, organization: session.organization, roles: session.roles };
  return { visitor, named, base };
}
