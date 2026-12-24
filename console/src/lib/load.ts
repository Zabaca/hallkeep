import type { Problem } from "./problem.ts";

/** Data a part shows: on its way, not coming, or here. */
export type Load<T> =
  | { state: "loading" }
  | { state: "failed"; problem: Problem; retry?: (() => void) | undefined }
  | { state: "ready"; value: T };

export const loading = { state: "loading" } as const;
export const ready = <T>(value: T): Load<T> => ({ state: "ready", value });
