import type { ComponentType } from "react";
import type { Api, Permission } from "../api/client.ts";
import type { Organization } from "../api/organization.ts";
import type { components } from "../api/schema.ts";
import type { Found } from "../frame/FindLine.tsx";

/** What the API calls each thing that happens. */
export type HappenedKind = components["schemas"]["AuditEntry"]["kind"];

type Loads<Props> = () => Promise<{ default: ComponentType<Props> }>;

/** Something a person can do, as the line at the top offers it. */
export interface Job {
  title: string;
  /** Other words that somebody may type for it. */
  words?: string;
  needs: Permission;
  /** Under the organization's address, such as `groups?open=new-group`. */
  to: string;
}

/** What opens beside a list, or beside whatever mentioned it. */
export interface ThingKind {
  /** What one of them is called: "Group". */
  title: string;
  needs: Permission;
  part: Loads<{ id: string }>;
}

/** How much of each kind the line at the top shows. */
export const MOST_FOUND = 5;

/** What the line at the top looks through. */
export interface Finds {
  title: string;
  /** Among the others, the lowest first. */
  order: number;
  needs: Permission;
  /** Only for what is typed in some form. */
  when?: (typed: string) => boolean;
  look: (
    api: Api,
    typed: string,
    /** To send with the request, so that an older one stops. */
    signal: AbortSignal,
    /** For what is offered to be done with a name: nothing that the reader may not do. */
    organization: Organization,
  ) => Promise<{ items: Found[]; more: boolean }>;
}

/**
 * A part of the console, in a folder of its own whose `area.ts` exports one of these as `area`. That
 * file is all that is loaded before the area is opened, so it imports no screen by itself.
 */
export interface Area {
  /** Under the organization's address. */
  path: string;
  title: string;
  /** "none": only in the menu of a customer's admin. */
  place: "bar" | "more" | "none";
  /** Where the area is one of the places of a customer of an app: its order there, and what it is called there. */
  customer?: { order: number; title?: string };
  /** Among the others in the same place, the lowest first. */
  order: number;
  needs: Permission;
  /** Without one the area is in no menu, and its things still open beside others. */
  screen?: Loads<object>;
  /** By the kind that stands in the address: `?open=group.<id>`. */
  things?: Record<string, ThingKind>;
  jobs?: readonly Job[];
  finds?: Finds;
  /**
   * What to do about a problem, by its code, for someone in front of a page. Only where the API's own
   * `fix` speaks to a program.
   */
  fixes?: Record<string, string>;
  /**
   * What someone did, after their name, with what the entry names in braces: `"added the group
   * {group}"`. Without it the entry is told in the API's own words.
   */
  told?: Partial<Record<HappenedKind, string>>;
  /** What a setting is called in the log, by its name in the API. */
  settings?: Record<string, string>;
}
