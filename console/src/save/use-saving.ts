import { type ReactNode, useCallback, useEffect, useRef, useState } from "react";
import type { Got } from "../api/client.ts";
import { useOrganization } from "../api/organization.ts";
import { type Read, readAgain } from "../api/read.ts";
import { ProblemError } from "../lib/problem.ts";
import {
  afterSaving,
  change,
  changesTo,
  conflictsWith,
  type Draft,
  type Fields,
  keepMine,
  madeOf,
  shownOver,
  type Value,
  without,
} from "./draft.ts";
import { forgetOnce, keepDraft, keptDraft, onceFor } from "./kept.ts";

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
  /** Of what was just added, until they have it. */
  secret?: MadeSecret | undefined;
}

export interface MadeSecret {
  label: string;
  /** Null when it was made and cannot be shown any more. */
  value: string | null;
  another: () => Promise<void>;
  done: () => void;
  /** What is needed along with it, and shown only as long as it is. */
  beside?: ReactNode;
  /** What is shown first and large in place of the bare secret, which it holds. */
  first?: SecretFirst | undefined;
}

export interface SecretFirst {
  heading: string;
  value: string;
  what: string;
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
 * the version they rest on, which the API gives for everything that can be changed. When somebody
 * else changed other fields meanwhile, both stay. When it was the same field, nothing is sent until
 * one of the two is chosen (`SavingForm` shows them). What is changed while the rest is being saved
 * stays, and is not saved yet.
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
  /**
   * Answers with the thing as it is then. `there` is the thing that the changes are held against, which is not `value`
   * once somebody else saved meanwhile: whatever is sent beside the changes is read from it.
   */
  send: (changes: Partial<T>, version: string, there: A) => Promise<Got<A>>;
}): Saving<T> => {
  const { draft, latest, put } = useDraft(name);
  const [saved, setSaved] = useState(false);
  const now = fields(value);

  const save = async () => {
    // What they pressed Save for. What they change after that is not sent, however often it is tried.
    const asked = latest.current;
    let on: Got<A> = { value, version: read.version };
    for (let tried = 1; ; tried += 1) {
      const there = fields(on.value);
      if (conflictsWith(there, asked).length > 0) return;
      const changes = changesTo(there, asked);
      if (Object.keys(changes).length === 0) {
        put(afterSaving(latest.current, madeOf(asked), there));
        break;
      }
      if (on.version === undefined) throw new Error(`what ${name} changes has no version`);
      try {
        const got = await send(changes, on.version, on.value);
        // The page shows this from here on, whether or not anything can be read again.
        read.put(got);
        put(afterSaving(latest.current, madeOf(asked), fields(got.value)));
        break;
      } catch (thrown) {
        const old = thrown instanceof ProblemError && thrown.problem.code === "version_old";
        if (!old || tried === TRIES) throw thrown;
        on = await read.fresh();
      }
    }
    setSaved(Object.keys(latest.current).length === 0);
    readAgain();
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

/** Where trying again cannot give what the first try made. */
const startsOver = /^(made_and_removed|idempotency_key_reused)$/;

/**
 * The one way to create something. When no answer came, trying again gives what the first try made and
 * creates nothing twice, also after the page was loaded again: the same thing goes with the same
 * `once`. Nothing can be typed while it is being added, because it would be in no form afterwards.
 *
 * When what is made has a secret, say so with `secret`. `SavingForm` then shows it once before
 * `onMade`. When its answer was lost the API gives it no second time, and another one is offered.
 */
export const useAdding = <T extends Fields, Made>({
  name,
  empty,
  send,
  onMade,
  secret,
}: {
  /** What the draft is kept under, such as `new-group`. */
  name: string;
  empty: T;
  send: (values: T, once: string) => Promise<Got<Made>>;
  onMade: (made: Made) => void;
  secret?: {
    /** "client secret" */
    label: string;
    /** Null when the API does not give it again, undefined when this one has none. */
    of: (made: Made) => string | null | undefined;
    /**
     * Gives the thing with another secret, and ends the lost one when the new one does not take its
     * place by itself, or two would work.
     */
    another: (made: Made) => Promise<Made>;
    /** What else is needed to use it, such as where to send it. */
    beside?: (made: Made) => ReactNode;
    first?: (made: Made) => SecretFirst | undefined;
  };
}): Saving<T> => {
  const organization = useOrganization();
  const { draft, latest, put } = useDraft(name);
  // With its secret, so it is in no storage and goes with the page.
  const [made, setMade] = useState<{ it: Made }>();
  const adding = useRef(false);
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  const save = async () => {
    const values = shownOver(empty, latest.current);
    const once = onceFor(organization, name, JSON.stringify(values));
    adding.current = true;
    try {
      const { value } = await send(values, once);
      readAgain();
      // Nobody saw that it was made. The draft and its `once` stay, so that whoever opens the form
      // again and sends it gets this one, and not another.
      if (!alive.current) return;
      put({});
      forgetOnce(organization, name);
      if (secret?.of(value) === undefined) onMade(value);
      else setMade({ it: value });
    } catch (thrown) {
      if (thrown instanceof ProblemError && startsOver.test(thrown.problem.code)) {
        forgetOnce(organization, name);
      }
      throw thrown;
    } finally {
      adding.current = false;
    }
  };

  const set = (field: string, to: Value) => {
    if (!adding.current) put(change(latest.current, empty, field, to));
  };
  const shown = shownOver(empty, draft);
  return {
    field: fieldsOf(shown, set),
    values: shown,
    unsaved: Object.keys(changesTo(empty, draft)).length > 0,
    undo: () => put({}),
    conflicts: [],
    keep: () => {},
    take: () => {},
    save,
    saved: false,
    secret:
      made === undefined || secret === undefined
        ? undefined
        : {
            label: secret.label,
            value: secret.of(made.it) ?? null,
            another: async () => {
              const it = await secret.another(made.it);
              readAgain();
              if (alive.current) setMade({ it });
            },
            done: () => onMade(made.it),
            beside: secret.beside?.(made.it),
            first: secret.first?.(made.it),
          },
  };
};
