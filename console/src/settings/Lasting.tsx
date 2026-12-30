import { useId } from "react";
import { useApi, useOrganization } from "../api/organization.ts";
import type { Read } from "../api/read.ts";
import { Field } from "../kit/Form.tsx";
import { ProblemError } from "../lib/problem.ts";
import { SavingForm } from "../save/SavingForm.tsx";
import { type FieldOf, useSaving } from "../save/use-saving.ts";
import { words as text } from "./Lasting.words.ts";
import { lasts } from "./summaries.ts";
import { useFileWord } from "./use-file-word.ts";
import { IN_MINUTES, inUnits, type Rules, type Unit } from "./usual.ts";
import { words } from "./words.ts";

/** A time such as "7 days". Its number and its unit are one value: either alone means nothing beside another's. */
const timeOf = (minutes: number): string => {
  const { value, unit } = inUnits(minutes);
  return `${value} ${unit}`;
};

const partsOf = (time: string): { number: string; unit: Unit } => {
  const at = time.lastIndexOf(" ");
  return { number: time.slice(0, at), unit: time.slice(at + 1) as Unit };
};

const fieldsOf = (rules: Rules) => ({
  longest_hours: timeOf(rules.longest_hours * 60),
  idle_minutes: timeOf(rules.idle_minutes),
});

/** The minutes that a time is, when its number is a whole one at all. */
const minutesOf = (time: string): number | undefined => {
  const { number, unit } = partsOf(time);
  return /^\d{1,7}$/.test(number.trim()) ? Number(number) * IN_MINUTES[unit] : undefined;
};

const wrong = (field: string) =>
  new ProblemError({ code: "value_wrong", title: text.notANumber, detail: "", field });

export const Lasting = ({ rules, read }: { rules: Rules; read: Read<Rules> }) => {
  const api = useApi();
  const may = useOrganization().may("change_organization");
  const file = useFileWord();
  const saving = useSaving({
    name: "rules.lasting",
    read,
    value: rules,
    fields: fieldsOf,
    send: async (changes, version) => {
      const body: { longest_hours?: number; idle_minutes?: number } = {};
      if (changes.longest_hours !== undefined) {
        const minutes = minutesOf(changes.longest_hours);
        if (minutes === undefined) throw wrong("longest_hours");
        body.longest_hours = minutes / 60;
      }
      if (changes.idle_minutes !== undefined) {
        const minutes = minutesOf(changes.idle_minutes);
        if (minutes === undefined) throw wrong("idle_minutes");
        body.idle_minutes = minutes;
      }
      try {
        return file.heard(await api.patch("/rules", {}, body, { version }));
      } catch (thrown) {
        if (!(thrown instanceof ProblemError)) throw thrown;
        const field = thrown.problem.field ?? Object.keys(body)[0];
        throw new ProblemError({ ...thrown.problem, field, faults: undefined });
      }
    },
  });
  if (!may) return <p>{words.cannot}</p>;

  const longest = minutesOf(saving.values.longest_hours);
  const idle = minutesOf(saving.values.idle_minutes);
  const was = rules.longest_hours * 60;
  return (
    <>
      {rules.set_by_file !== null && <p>{words.byFile(rules.set_by_file)}</p>}
      <SavingForm
        saving={saving}
        label={text.form}
        submit={words.save}
        busy={words.busy}
        labels={{ longest_hours: text.longest, idle_minutes: text.idle }}
      >
        <Time
          {...saving.field("longest_hours")}
          label={text.longest}
          unitLabel={text.longestUnit}
          of={["hours", "days"]}
        />
        <p className="help">{text.longestHelp}</p>
        <Time
          {...saving.field("idle_minutes")}
          label={text.idle}
          unitLabel={text.idleUnit}
          of={["minutes", "hours", "days"]}
        />
        <p className="help">{text.idleHelp}</p>
        {saving.unsaved && longest !== undefined && idle !== undefined && (
          <div className="effect" role="status">
            <h3>{words.does}</h3>
            {longest < was && <p>{text.effect.shorter(lasts(longest))}</p>}
            {longest > was && <p>{text.effect.longer}</p>}
            {idle < rules.idle_minutes && <p>{text.effect.shorterIdle(lasts(idle))}</p>}
            {idle > rules.idle_minutes && <p>{text.effect.longerIdle}</p>}
          </div>
        )}
      </SavingForm>
      {file.word !== undefined && <p role="status">{file.word}</p>}
    </>
  );
};

/** A number and the unit it is of. */
const Time = ({
  name,
  value,
  onChange,
  label,
  unitLabel,
  of,
}: FieldOf<string> & { label: string; unitLabel: string; of: readonly Unit[] }) => {
  const { number, unit } = partsOf(value);
  return (
    <div className="number-and-unit">
      <Field
        name={name}
        label={label}
        value={number}
        onChange={(typed) => onChange(`${typed} ${unit}`)}
      />
      <Units
        label={unitLabel}
        value={unit}
        onChange={(chosen) => onChange(`${number} ${chosen}`)}
        of={of}
        one={number === "1"}
      />
    </div>
  );
};

const Units = ({
  label,
  value,
  onChange,
  of,
  one,
}: {
  /** Whether the number beside it is one, so that the unit is said in the singular. */
  one: boolean;
  label: string;
  value: string;
  onChange: (value: string) => void;
  of: readonly Unit[];
}) => {
  const id = useId();
  // What is set is always offered, also a unit that is not among the usual ones.
  const offered = of.includes(value as Unit) ? of : [value as Unit, ...of];
  return (
    <div className="field">
      <label htmlFor={id} className="visually-hidden">
        {label}
      </label>
      <select
        id={id}
        className="input"
        value={value}
        onChange={(event) => onChange(event.target.value)}
      >
        {offered.map((unit) => (
          <option key={unit} value={unit}>
            {one ? text.unit[unit] : text.units[unit]}
          </option>
        ))}
      </select>
    </div>
  );
};
