import type { ComponentType } from "react";
import type { Permission } from "../api/client.ts";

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

/**
 * A part of the console, in a folder of its own whose `area.ts` exports one of these as `area`. That
 * file is all that is loaded before the area is opened, so it imports no screen by itself.
 */
export interface Area {
  /** Under the organization's address. */
  path: string;
  title: string;
  place: "bar" | "more";
  /** Among the others in the same place, the lowest first. */
  order: number;
  needs: Permission;
  /** Without one the area is in no menu, and its things still open beside others. */
  screen?: Loads<object>;
  /** By the kind that stands in the address: `?open=group.<id>`. */
  things?: Record<string, ThingKind>;
  jobs?: readonly Job[];
}
