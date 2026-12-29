import { useEffect, useRef } from "react";
import { Button } from "../kit/Button.tsx";
import { Field } from "../kit/Form.tsx";
import { moveFocus } from "../lib/focus.ts";
import type { FieldOf } from "../save/use-saving.ts";
import { words } from "./Settings.words.ts";

/** A list that is sent whole: one field for each, so that what is wrong is said at its own. */
export const AddressList = ({
  name,
  label,
  help,
  value,
  onChange,
  least = 0,
  about,
}: FieldOf<readonly string[]> & {
  label: string;
  help?: string | undefined;
  /** So many cannot be removed, because there is none without them. */
  least?: number;
  /** What there is to know of one of them. */
  about?: ((address: string) => string | undefined) | undefined;
}) => {
  const box = useRef<HTMLFieldSetElement>(null);
  const added = useRef(false);
  useEffect(() => {
    if (!added.current) return;
    added.current = false;
    const all = box.current?.querySelectorAll("input");
    moveFocus(all?.[value.length - 1]);
  }, [value.length]);
  return (
    <fieldset className="field" ref={box}>
      <legend>{label}</legend>
      {help !== undefined && <p className="help">{help}</p>}
      {value.map((one, at) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: the API names what is wrong by its place
        <div key={at} className="listed">
          <Field
            name={`${name}[${at}]`}
            label={words.nth(label, at + 1)}
            value={one}
            onChange={(next) => onChange(value.map((old, i) => (i === at ? next : old)))}
            help={about?.(one)}
            mono
          />
          {value.length > least && (
            <button
              type="button"
              className="link-button"
              aria-label={words.removeOf(label, at + 1)}
              onClick={() => onChange(value.filter((_, i) => i !== at))}
            >
              {words.remove}
            </button>
          )}
        </div>
      ))}
      <div>
        <Button
          data-add={name}
          onClick={() => {
            added.current = true;
            onChange([...value, ""]);
          }}
        >
          {words.another}
        </Button>
      </div>
    </fieldset>
  );
};
