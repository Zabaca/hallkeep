import { useState } from "react";
import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { type Read, useRead } from "../api/read.ts";
import { addressIn } from "../app/areas.ts";
import { Thing } from "../app/Page.tsx";
import { Field } from "../kit/Form.tsx";
import { ProblemError } from "../lib/problem.ts";
import { SavingForm } from "../save/SavingForm.tsx";
import { useSaving } from "../save/use-saving.ts";
import { words as text } from "./Kept.words.ts";
import { useFileWord } from "./use-file-word.ts";
import { words } from "./words.ts";

type Organization = Answer<"get", "">;

export const Kept = () => {
  const settings = useRead("", {});
  return (
    <Thing
      of={settings.load}
      kind={words.title}
      title={() => words.groups.log}
      under={(it) => words.logNow(it.audit_kept_days)}
    >
      {(it) => <Days settings={it} read={settings} />}
    </Thing>
  );
};

const Days = ({ settings, read }: { settings: Organization; read: Read<Organization> }) => {
  const api = useApi();
  const organization = useOrganization();
  const file = useFileWord();
  const [ticked, setTicked] = useState<string>();
  const saving = useSaving({
    name: "organization.log",
    read,
    value: settings,
    fields: (it) => ({ days: String(it.audit_kept_days) }),
    send: async (changes, version, there) => {
      const days = changes.days ?? "";
      const wrong = (title: string) =>
        new ProblemError({ code: "value_wrong", title, detail: "", field: "days" });
      if (!/^\d{1,5}$/.test(days.trim())) throw wrong(text.notANumber);
      if (Number(days) < there.audit_kept_days && ticked !== days) throw wrong(text.tickFirst);
      try {
        const body = { audit_kept_days: Number(days) };
        return file.heard(await api.patch("", {}, body, { version }));
      } catch (thrown) {
        if (!(thrown instanceof ProblemError)) throw thrown;
        throw new ProblemError({ ...thrown.problem, field: "days", faults: undefined });
      }
    },
  });
  const log = <a href={addressIn(organization.name, "audit-log")}>{text.read}</a>;
  if (!organization.may("change_organization")) {
    return (
      <>
        <p>{words.cannot}</p>
        <p>{log}</p>
      </>
    );
  }
  const days = saving.field("days");
  const number = Number(days.value);
  const less = saving.unsaved && number > 0 && number < settings.audit_kept_days;
  return (
    <>
      {settings.set_by_file !== null && <p>{words.byFile(settings.set_by_file)}</p>}
      <SavingForm
        saving={saving}
        label={text.form}
        submit={words.save}
        busy={words.busy}
        labels={{ days: text.days }}
      >
        <Field {...days} label={text.days} help={text.daysHelp} />
        {less && (
          <div className="effect">
            <h3>{words.does}</h3>
            <p role="status">{text.effect.less(number)}</p>
            {organization.role !== "owner" && <p>{text.owner}</p>}
            <label className="check">
              <input
                type="checkbox"
                checked={ticked === days.value}
                onChange={(event) => setTicked(event.target.checked ? days.value : undefined)}
              />
              <b>{text.remove(number)}</b>
            </label>
          </div>
        )}
        {saving.unsaved && number > settings.audit_kept_days && (
          <div className="effect" role="status">
            <h3>{words.does}</h3>
            <p>{text.effect.more(number)}</p>
          </div>
        )}
      </SavingForm>
      {file.word !== undefined && <p role="status">{file.word}</p>}
      <p>{log}</p>
    </>
  );
};
