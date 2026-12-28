import { type ReactNode, useEffect, useRef } from "react";
import { ActionButton, Button, type Tone } from "../kit/Button.tsx";
import { Form } from "../kit/Form.tsx";
import { SecretOnce } from "../kit/SecretOnce.tsx";
import { hasBegun } from "../lib/begun.ts";
import type { Fields, Value } from "./draft.ts";
import { unknownIn } from "./draft.ts";
import { words } from "./SavingForm.words.ts";
import type { MadeSecret, Saving } from "./use-saving.ts";
import "./SavingForm.css";

const said = (value: Value): string => {
  if (typeof value === "boolean") return value ? words.on : words.off;
  if (typeof value === "string") return value === "" ? words.empty : value;
  return value.length === 0 ? words.empty : value.join(", ");
};

/**
 * A form for `useSaving` or `useAdding`: it says what is not saved, puts it back, shows what the API
 * says at the field it is about, and both values when somebody else changed the same field. Once
 * something with a secret was added, that stands in its place.
 */
export function SavingForm<T extends Fields>({
  saving,
  label,
  submit,
  busy,
  labels,
  tone,
  cancel,
  advanced,
  children,
}: {
  /** An `Advanced` part with its fields, below the button. */
  advanced?: ReactNode;
  /** Of something new that can be left: "Cancel" stands in place of what is not saved. */
  cancel?: (() => void) | undefined;
  saving: Saving<T>;
  /** Names the form to a screen reader. */
  label: string;
  /** What the button does, "Add the group", and says while it does: "Adding…". */
  submit: string;
  busy: string;
  /** What each field is called on the page. */
  labels: { [K in keyof T & string]: string };
  tone?: Tone;
  children: ReactNode;
}) {
  const { conflicts, unsaved } = saving;
  const box = useRef<HTMLDivElement>(null);
  const some = conflicts.length > 0;
  /** When it was saved last. What somebody else changed can also be read while nothing is saved. */
  const sent = useRef(0);
  useEffect(() => {
    if (some && !hasBegun(sent.current)) box.current?.focus();
  }, [some]);
  if (saving.secret !== undefined) return <Secret of={saving.secret} />;
  const save = async () => {
    sent.current = performance.now();
    await saving.save();
    // Nothing was sent while there is still one to choose.
    if (!hasBegun(sent.current)) box.current?.focus();
  };
  return (
    <Form
      label={label}
      submit={{ label: submit, busyLabel: busy, action: save }}
      tone={tone ?? "main"}
      advanced={advanced}
      unsaved={unsaved && cancel === undefined}
      aside={
        cancel !== undefined ? (
          <button type="button" className="link-button" onClick={cancel}>
            {words.cancel}
          </button>
        ) : unsaved ? (
          <button type="button" className="link-button" onClick={saving.undo}>
            {words.undo}
          </button>
        ) : (
          <span role="status" className="saved">
            {saving.saved ? words.saved : ""}
          </span>
        )
      }
    >
      {children}
      {some && (
        <div className="meanwhile" role="alert" tabIndex={-1} ref={box}>
          <h3>{words.meanwhile}</h3>
          <p>{words.choose}</p>
          {conflicts.map(({ name, theirs, mine }) => (
            <dl key={name} aria-label={labels[name]}>
              <div>
                <dt>{words.theirs(labels[name] ?? name)}</dt>
                <dd>{said(theirs)}</dd>
                <dd>
                  <Button onClick={() => saving.take(name)}>{words.take}</Button>
                </dd>
              </div>
              <div>
                <dt>{words.mine}</dt>
                <dd>{said(mine)}</dd>
                <dd>
                  <Button onClick={() => saving.keep(name)}>{words.keep}</Button>
                </dd>
              </div>
            </dl>
          ))}
        </div>
      )}
    </Form>
  );
}

/** The secret of what was just added, or that it is lost and how to get another. */
const Secret = ({ of }: { of: MadeSecret }) => {
  const { label, value } = of;
  const box = useRef<HTMLElement>(null);
  useEffect(() => box.current?.focus(), []);
  return (
    <section ref={box} tabIndex={-1} className="made" aria-label={words.made}>
      {value === null ? (
        <div className="stack-tight">
          <h2>{words.lost.title(label)}</h2>
          <p>{words.lost.detail}</p>
          <ActionButton
            tone="main"
            label={words.lost.another(label)}
            busyLabel={words.lost.making}
            action={of.another}
          >
            <Button onClick={of.done}>{words.lost.without}</Button>
          </ActionButton>
        </div>
      ) : (
        <SecretOnce label={label} value={value} first={of.first} onKept={of.done}>
          {of.beside}
        </SecretOnce>
      )}
    </section>
  );
};

/**
 * Says which settings are there that the page has no place for, as after an update that this page
 * does not know of. They are never sent, so they stay as they are.
 */
export const NotShown = ({ of, known }: { of: object; known: readonly string[] }) => {
  const names = unknownIn(of, known);
  if (names.length === 0) return null;
  return (
    <p className="soft">
      {words.notShown(names.length)}{" "}
      {names.map((name, at) => (
        <span key={name}>
          {at > 0 && ", "}
          <code>{name}</code>
        </span>
      ))}
      . {words.stays}
    </p>
  );
};
