import { useCallback, useEffect, useRef, useState } from "react";
import type { Got } from "../api/client.ts";
import { useOrganization } from "../api/organization.ts";
import { type Read, readAgain } from "../api/read.ts";
import { ProblemError } from "../lib/problem.ts";
import {
  change,
  changesTo,
  conflictsWith,
  type Draft,
  type Fields,
  keepMine,
  shownOver,
  type Value,
  without,
} from "./draft.ts";
import { keepDraft, keptDraft } from "./kept.ts";

/** What a `Field` or a form's other parts take. */
export interface FieldOf<V> {
  name: string;
  value: V;
  onChange: (value: V) => void;
}

export interface Saving<T extends Fields = Fields> {
  field: <K extends keyof T & string>(name: K) => FieldOf<T[K]>;
  values: T;
  unsaved: boolean;
  /** Put back as it was. */
  undo: () => void;
  /** Fields that somebody else changed meanwhile, and what they are now. */
  conflicts: { name: string; theirs: Value; mine: Value }[];
  keep: (name: string) => void;
  take: (name: string) => void;
  save: () => Promise<void>;
  /** Whether it was saved, and nothing was changed since. */
  saved: boolean;
}

const useDraft = (name: string) => {
  const organization = useOrganization();
  const [draft, setDraft] = useState<Draft>(() => keptDraft(organization, name));
  const latest = useRef(draft);
  const put = useCallback(
    (next: Draft) => {
      latest.current = next;
      setDraft(next);
      keepDraft(organization, name, next);
    },
    [organization, name],
  );
  return { draft, latest, put };
};

const fieldsOf =
  <T extends Fields>(shown: T, set: (name: string, value: Value) => void): Saving<T>["field"] =>
  (name) => ({ name, value: shown[name], onChange: (value) => set(name, value) });

const TRIES = 3;

/**
 * The one way to change something that is there. Only the fields that were changed are sent, held to
 * the version they rest on; where the API has none, the thing is read again first. When somebody else
 * changed other fields meanwhile, both stay. When it was the same field, nothing is sent until one of
 * the two is chosen (`SavingForm` shows them).
 *
 * `name` is what the draft is kept under, such as `app.<id>`. Give the part a `key` with the same id.
 */
export const useSaving = <A, T extends Fields>({
  name,
  read,
  value,
  fields,
  send,
}: {
  name: string;
  /** Where the thing was read, and what came of it. */
  read: Read<A>;
  value: A;
  /** The fields that the form changes, by their names in the API. */
  fields: (value: A) => T;
  send: (changes: Partial<T>, version: string | undefined) => Promise<unknown>;
}): Saving<T> => {
  const { draft, latest, put } = useDraft(name);
  const [saved, setSaved] = useState(false);
  const now = fields(value);

  const save = async () => {
    const { version, fresh } = read;
    let on: Got<A> = version === undefined ? await fresh() : { value, version };
    for (let tried = 1; ; tried += 1) {
      const there = fields(on.value);
      if (conflictsWith(there, latest.current).length > 0) return;
      const changes = changesTo(there, latest.current);
      if (Object.keys(changes).length === 0) break;
      try {
        await send(changes, on.version);
        break;
      } catch (thrown) {
        const old = thrown instanceof ProblemError && thrown.problem.code === "version_old";
        if (!old || tried === TRIES) throw thrown;
        on = await fresh();
      }
    }
    // First what is there now, so that the form never shows the old value again.
    await readAgain();
    put({});
    setSaved(true);
  };

  const set = (field: string, to: Value) => {
    setSaved(false);
    put(change(latest.current, now, field, to));
  };
  const shown = shownOver(now, draft);
  return {
    field: fieldsOf(shown, set),
    values: shown,
    unsaved: Object.keys(changesTo(now, draft)).length > 0,
    undo: () => put({}),
    conflicts: conflictsWith(now, draft).map((one) => ({
      name: one,
      theirs: now[one] ?? "",
      mine: draft[one]?.now ?? "",
    })),
    keep: (one) => put(keepMine(latest.current, now, one)),
    take: (one) => put(without(latest.current, one)),
    save,
    saved,
  };
};

/**
 * The one way to create something. Trying again after no answer came creates nothing twice, because
 * the same thing goes with the same `once`.
 */
export const useAdding = <T extends Fields, Made>({
  name,
  empty,
  send,
  onMade,
}: {
  /** What the draft is kept under, such as `new-group`. */
  name: string;
  empty: T;
  send: (values: T, once: string) => Promise<Got<Made>>;
  onMade: (made: Made) => void;
}): Saving<T> => {
  const { draft, latest, put } = useDraft(name);
  const once = useRef({ of: "", key: "" });
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  const save = async () => {
    const values = shownOver(empty, latest.current);
    const of = JSON.stringify(values);
    if (once.current.of !== of) once.current = { of, key: crypto.randomUUID() };
    const { value } = await send(values, once.current.key);
    put({});
    await readAgain();
    if (alive.current) onMade(value);
  };

  const shown = shownOver(empty, draft);
  return {
    field: fieldsOf(shown, (field, to) => put(change(latest.current, empty, field, to))),
    values: shown,
    unsaved: Object.keys(changesTo(empty, draft)).length > 0,
    undo: () => put({}),
    conflicts: [],
    keep: () => {},
    take: () => {},
    save,
    saved: false,
  };
};
