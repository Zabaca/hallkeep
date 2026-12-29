import { type ReactNode, useEffect, useRef } from "react";
import { Button } from "../../kit/Button.tsx";
import { Field } from "../../kit/Form.tsx";
import { moveFocus } from "../../lib/focus.ts";
import type { FieldOf } from "../../save/use-saving.ts";
import { AddressList } from "../AddressList.tsx";
import { Choice } from "../Choice.tsx";
import { Tick } from "../Tick.tsx";
import { words } from "./Fields.words.ts";
import { attributeOf, type Fields, keptAttribute, type Naming, numberOf } from "./to-send.ts";

/** Each field by its name here. What it is called in the API is this part's to know. */
type Of = { [K in keyof Fields]: FieldOf<Fields[K]> };

/** What has to be known of an app before anybody can sign in to it. `onId` when its id was typed. */
export const Basics = ({ of, onId }: { of: Of; onId: () => void }) => {
  const numbers = of.numbers.value;
  const about = (address: string) => {
    const number = numberOf(numbers, address);
    return number === undefined ? undefined : words.number(number);
  };
  return (
    <>
      <Field {...of.id} name="saml.id" label={words.id} help={words.idHelp} onLeave={onId} mono />
      <AddressList
        {...of.addresses}
        name="saml.addresses"
        label={words.address}
        help={words.addressHelp}
        least={1}
        about={about}
      />
      <Choice<Naming>
        {...of.naming}
        name="saml.naming"
        legend={words.naming.legend}
        options={[
          { id: "address", label: words.naming.address },
          { id: "permanent_id", label: words.naming.permanent },
        ]}
        note={words.naming.note}
      />
    </>
  );
};

/** What is as usual for most apps. `certificates` stands in place of the field for them, always. */
export const Rarer = ({ of, certificates }: { of: Of; certificates?: ReactNode }) => {
  const checks = of.checks;
  return (
    <>
      <Attributes {...of.attributes} />
      <Choice
        {...of.signed}
        name="saml.signed"
        legend={words.signed.legend}
        options={[
          { id: "both", label: words.signed.both },
          { id: "answer", label: words.signed.answer },
          { id: "assertion", label: words.signed.assertion },
        ]}
      />
      <Tick {...checks} label={words.checks} note={words.checksNote} />
      {certificates}
      {certificates === undefined && checks.value && (
        <Field
          {...of.certificates}
          name="saml.certificates"
          label={words.certificates}
          help={words.certificatesHelp}
          multiline
          mono
        />
      )}
      <Tick {...of.anyway} label={words.anyway} note={words.anywayNote} />
    </>
  );
};

/** What an app is told of a person beside who it is: its word for each, and what that is filled from. */
const Attributes = ({ value, onChange }: FieldOf<readonly string[]>) => {
  const box = useRef<HTMLFieldSetElement>(null);
  const added = useRef(false);
  useEffect(() => {
    if (!added.current) return;
    added.current = false;
    const all = box.current?.querySelectorAll("input");
    moveFocus(all?.[value.length - 1]);
  }, [value.length]);
  const put = (at: number, name: string, from: string) =>
    onChange(value.map((old, i) => (i === at ? keptAttribute(name, from) : old)));
  return (
    <fieldset className="field" ref={box}>
      <legend>{words.attributes}</legend>
      <p className="help">{words.attributesHelp}</p>
      {value.map((one, at) => {
        const { name, from } = attributeOf(one);
        return (
          // biome-ignore lint/suspicious/noArrayIndexKey: the API names what is wrong by its place
          <div key={at} className="listed told-of">
            <Field
              name={`saml.attributes[${at}]`}
              label={words.nth(at + 1)}
              value={name}
              onChange={(next) => put(at, next, from)}
              mono
            />
            <select
              className="input"
              aria-label={words.from(at + 1)}
              value={from}
              onChange={(event) => put(at, name, event.target.value)}
            >
              {words.sources.map((source) => (
                <option key={source} value={source}>
                  {words.source(source)}
                </option>
              ))}
            </select>
            <button
              type="button"
              className="link-button"
              aria-label={words.removeOf(at + 1)}
              onClick={() => onChange(value.filter((_, i) => i !== at))}
            >
              {words.remove}
            </button>
          </div>
        );
      })}
      <div>
        <Button
          onClick={() => {
            added.current = true;
            onChange([...value, keptAttribute("", "address")]);
          }}
        >
          {words.more}
        </Button>
      </div>
    </fieldset>
  );
};
