import { type ReactNode, useEffect, useRef } from "react";
import { Button, type Tone } from "../kit/Button.tsx";
import { Form } from "../kit/Form.tsx";
import type { Fields, Value } from "./draft.ts";
import { unknownIn } from "./draft.ts";
import { words } from "./SavingForm.words.ts";
import type { Saving } from "./use-saving.ts";
import "./SavingForm.css";

const said = (value: Value): string => {
  if (typeof value === "boolean") return value ? words.on : words.off;
  if (typeof value === "string") return value === "" ? words.empty : value;
  return value.length === 0 ? words.empty : value.join(", ");
};

/**
 * A form for `useSaving` or `useAdding`: it says what is not saved, puts it back, shows what the API
 * says at the field it is about, and both values when somebody else changed the same field.
 */
export function SavingForm<T extends Fields>({
  saving,
  label,
  submit,
  busy,
  labels,
  tone,
  children,
}: {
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
  useEffect(() => {
    if (some) box.current?.focus();
  }, [some]);
  const save = async () => {
    await saving.save();
    // Nothing was sent while there is still one to choose.
    box.current?.focus();
  };
  return (
    <Form
      label={label}
      submit={{ label: submit, busyLabel: busy, action: save }}
      tone={tone ?? "main"}
      unsaved={unsaved}
      aside={
        unsaved ? (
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
