import { useId, useState } from "react";
import { useApi, useOrganization } from "../api/organization.ts";
import type { Read } from "../api/read.ts";
import { Field } from "../kit/Form.tsx";
import { ProblemError } from "../lib/problem.ts";
import { SavingForm } from "../save/SavingForm.tsx";
import { useSaving } from "../save/use-saving.ts";
import { Effect } from "./Effect.tsx";
import { words as text } from "./Lasting.words.ts";
import { lasts } from "./summaries.ts";
import { useFileWord } from "./use-file-word.ts";
import { IN_MINUTES, inUnits, type Rules, type Unit } from "./usual.ts";
import { words } from "./words.ts";

const fieldsOf = (rules: Rules) => {
  const longest = inUnits(rules.longest_hours * 60);
  const idle = inUnits(rules.idle_minutes);
  return {
    longest: String(longest.value),
    longest_unit: longest.unit as string,
    idle: String(idle.value),
    idle_unit: idle.unit as string,
  };
};

/** The minutes that a number of a unit is, when it is a whole number at all. */
const minutesOf = (value: string, unit: string): number | undefined =>
  /^\d{1,7}$/.test(value.trim()) ? Number(value) * IN_MINUTES[unit as Unit] : undefined;

const wrong = (field: string) =>
  new ProblemError({ code: "value_wrong", title: text.notANumber, detail: "", field });

export const Lasting = ({ rules, read }: { rules: Rules; read: Read<Rules> }) => {
  const api = useApi();
  const may = useOrganization().may("change_organization");
  const file = useFileWord();
  const [refused, setRefused] = useState<string>();
  const saving = useSaving({
    name: "rules.lasting",
    read,
    value: rules,
    fields: fieldsOf,
    send: async (changes, version) => {
      const all = { ...fieldsOf(rules), ...changes };
      const longest = minutesOf(all.longest, all.longest_unit);
      const idle = minutesOf(all.idle, all.idle_unit);
      if (longest === undefined) throw wrong("longest");
      if (idle === undefined) throw wrong("idle");
      const body = {
        ...("longest" in changes || "longest_unit" in changes
          ? { longest_hours: longest / 60 }
          : {}),
        ...("idle" in changes || "idle_unit" in changes ? { idle_minutes: idle } : {}),
      };
      setRefused(undefined);
      try {
        return file.heard(await api.patch("/rules", {}, body, { version }));
      } catch (thrown) {
        if (!(thrown instanceof ProblemError)) throw thrown;
        setRefused(JSON.stringify(body));
        const named = thrown.problem.field ?? Object.keys(body)[0];
        const field = named === "idle_minutes" ? "idle" : "longest";
        throw new ProblemError({ ...thrown.problem, field, faults: undefined });
      }
    },
  });
  if (!may) return <p>{words.cannot}</p>;

  const longest = minutesOf(saving.values.longest, saving.values.longest_unit);
  const idle = minutesOf(saving.values.idle, saving.values.idle_unit);
  const was = rules.longest_hours * 60;
  const asked = {
    ...(longest === undefined || longest === was ? {} : { longest_hours: longest / 60 }),
    ...(idle === undefined || idle === rules.idle_minutes ? {} : { idle_minutes: idle }),
  };
  const sentences = ({ longest_hours, idle_minutes }: typeof asked) => {
    const long = longest_hours === undefined ? was : longest_hours * 60;
    const away = idle_minutes ?? rules.idle_minutes;
    return {
      stricter: [
        ...(long < was ? [text.effect.shorter(lasts(long))] : []),
        ...(away < rules.idle_minutes ? [text.effect.shorterIdle(lasts(away))] : []),
      ],
      looser: [
        ...(long > was ? [text.effect.longer] : []),
        ...(away > rules.idle_minutes ? [text.effect.longerIdle] : []),
      ],
    };
  };
  const whole = longest !== undefined && idle !== undefined;
  return (
    <>
      <SavingForm
        saving={saving}
        label={text.form}
        submit={words.save}
        busy={words.busy}
        labels={{
          longest: text.longest,
          longest_unit: text.longestUnit,
          idle: text.idle,
          idle_unit: text.idleUnit,
        }}
      >
        <div className="number-and-unit">
          <Field {...saving.field("longest")} label={text.longest} />
          <Units
            label={text.longestUnit}
            {...saving.field("longest_unit")}
            of={["hours", "days"]}
            one={saving.values.longest === "1"}
          />
        </div>
        <p className="help">{text.longestHelp}</p>
        <div className="number-and-unit">
          <Field {...saving.field("idle")} label={text.idle} />
          <Units
            label={text.idleUnit}
            {...saving.field("idle_unit")}
            of={["minutes", "hours", "days"]}
            one={saving.values.idle === "1"}
          />
        </div>
        <p className="help">{text.idleHelp}</p>
        <Effect
          change={saving.unsaved && whole && Object.keys(asked).length > 0 ? asked : undefined}
          version={read.version}
          refused={refused}
          sentences={sentences}
        />
      </SavingForm>
      {file.word !== undefined && <p role="status">{file.word}</p>}
    </>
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
