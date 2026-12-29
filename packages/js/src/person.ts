// Who somebody is, at which organization, and what they may do there: read from what Hallkeep says, in
// one place for a sign-in and for a token.

import { HallkeepError } from "./errors.ts";

/** The organization that somebody came through. To an app with customers it says which one they are at. */
export interface Organization {
  /** Never changes. Keep this with everything that is of one customer, and look for it by this. */
  id: string;
  /** Its short name, for addresses. It can change, and then be another's. */
  name: string;
  /** What to show to people, as text: somebody there typed it. It can change, and two can have the same. */
  title: string;
}

/** Who is signed in. */
export interface Person {
  /**
   * The id that does not change. **It is the same at every organization that they come through,** so it is
   * not enough to find what is theirs: keep that by `organization.id` and this together. By this alone,
   * what somebody has at one customer shows at another.
   */
  sub: string;
  /** What the organization that they came through calls them. */
  name?: string;
  /** Left out unless Hallkeep knows that the address is theirs. Another organization can show another one,
   * so it does not say who they are. */
  email?: string;
  emailVerified?: boolean;
}

/** Somebody, at one organization. */
export interface Present<Role extends string = string> {
  person: Person;
  organization: Organization;
  /** Their roles in this app, at this organization. Those that the app did not name are left out. */
  roles: Role[];
  /** Whether they have this role here. A role that the app did not name is an error, and not a no. */
  hasRole(role: Role): boolean;
}

/** What is kept of somebody between two answers of Hallkeep. */
export interface Told {
  person: Person;
  organization: Organization;
  roles: string[];
}

const ID = /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/;

/** The id of an organization as Hallkeep writes it, or undefined for what is none. */
export function organizationId(sent: string): string | undefined {
  const id = sent.toLowerCase();
  return ID.test(id) ? id : undefined;
}

/** The id in the claim `organization`. Undefined where it is not there. */
export function claimedId(claims: Record<string, unknown> | undefined): string | undefined {
  const { id } = (claims?.organization ?? {}) as { id?: unknown };
  return typeof id === "string" && id !== "" ? id : undefined;
}

/** What userinfo says of whoever `sub` is, at the organization `at`. Undefined when it is about another. */
export function told(sub: string, at: string, says: Record<string, unknown>): Told | undefined {
  if (claimedId(says) !== at) return undefined;
  const { name, title } = says.organization as Record<string, unknown>;
  return {
    person: {
      sub,
      ...(typeof says.name === "string" ? { name: says.name } : {}),
      ...(typeof says.email === "string" ? { email: says.email, emailVerified: says.email_verified === true } : {}),
    },
    organization: { id: at, name: typeof name === "string" ? name : "", title: typeof title === "string" ? title : "" },
    roles: Array.isArray(says.roles) ? says.roles.filter((role) => typeof role === "string") : [],
  };
}

/** Makes what an app works with, for the roles that it named. */
export function presents<Role extends string>(roles: readonly Role[]): (told: Told) => Present<Role> {
  const named = new Set<string>(roles);
  return ({ person, organization, roles: given }) => {
    const theirs = given.filter((role): role is Role => named.has(role));
    return {
      person,
      organization,
      roles: theirs,
      hasRole(role) {
        if (!named.has(role)) {
          throw new HallkeepError("settings", `The app asks for the role ${role} and does not name it. Add it to roles, as it is written in: hallkeep app-role list <app>`);
        }
        return theirs.includes(role);
      },
    };
  };
}

/** The id that is asked for, if one is. One that is named and is not there is a mistake in the app, such as a
 * part of the address that has another name: to pass over it would ask for none without a word. */
export function askedFor(at: { organization?: string } = {}): string | undefined {
  if (!("organization" in at)) return undefined;
  if (typeof at.organization === "string") return at.organization;
  throw new HallkeepError("settings", `The app asks for a sign-in at the organization ${at.organization}. Give the id from the address of the page, or leave organization out where a page is of none.`);
}

/** Turns away whoever is at another organization than the one that is asked for. */
export function mustBeAt(asked: string | undefined, here: Pick<Organization, "id" | "title">): void {
  if (asked === undefined || organizationId(asked) === here.id) return;
  throw new HallkeepError(
    "organization",
    `This is of another organization than ${here.title ? `${here.title}, where you are now` : "the one that this is for"}. Nothing was done.`,
    { organization: asked },
  );
}
