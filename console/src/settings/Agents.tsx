import { useEffect, useRef } from "react";
import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { type Read, useRead } from "../api/read.ts";
import { Thing } from "../app/Page.tsx";
import { Advanced } from "../kit/Advanced.tsx";
import { Checks } from "../kit/Form.tsx";
import { moveFocus } from "../lib/focus.ts";
import { ProblemError } from "../lib/problem.ts";
import { SavingForm } from "../save/SavingForm.tsx";
import { useWasKept } from "../save/use-kept.ts";
import { useSaving } from "../save/use-saving.ts";
import { words as text } from "./Agents.words.ts";
import { useFileWord } from "./use-file-word.ts";
import { words } from "./words.ts";

type Organization = Answer<"get", "">;

/** Whether a risky change by an agent waits for a person. */
export const Agents = () => {
  const settings = useRead("", {});
  return (
    <Thing
      of={settings.load}
      kind={words.title}
      title={() => words.groups.agents}
      under={(it) => words.agentsNow(it.agents_need_approval)}
    >
      {(it) => <Waits settings={it} read={settings} />}
    </Thing>
  );
};

const Waits = ({ settings, read }: { settings: Organization; read: Read<Organization> }) => {
  const api = useApi();
  const may = useOrganization().may("change_organization");
  const file = useFileWord();
  const open = useWasKept("organization.agents");
  const saving = useSaving({
    name: "organization.agents",
    read,
    value: settings,
    fields: (it) => ({ agents_need_approval: it.agents_need_approval }),
    send: async (changes, version) => {
      try {
        return file.heard(await api.patch("", {}, changes, { version }));
      } catch (thrown) {
        if (!(thrown instanceof ProblemError)) throw thrown;
        throw new ProblemError({ ...thrown.problem, field: "agents_need_approval" });
      }
    },
  });
  const on = settings.agents_need_approval;
  // Turning it off folds the form away or out, and the button that was pressed with it.
  const state = useRef<HTMLParagraphElement>(null);
  const was = useRef(on);
  useEffect(() => {
    if (was.current !== on) moveFocus(state.current);
    was.current = on;
  }, [on]);

  const waits = saving.field("agents_need_approval");
  const form = may && (
    <SavingForm
      saving={saving}
      label={text.form}
      submit={words.save}
      busy={words.busy}
      labels={{ agents_need_approval: text.wait }}
    >
      {/* One tick: its own words are all the heading that it needs. */}
      <div className="one-tick">
        <Checks
          name="agents_need_approval"
          legend={text.form}
          value={waits.value ? ["on"] : []}
          onChange={(value) => waits.onChange(value.includes("on"))}
          options={[{ id: "on", label: text.wait, note: text.people }]}
        />
      </div>
      {saving.unsaved && (
        <div className="effect" role="status">
          <h3>{text.next}</h3>
          <p>{waits.value ? text.turnedOn : text.turnedOff}</p>
        </div>
      )}
    </SavingForm>
  );
  return (
    <>
      {settings.set_by_file !== null && <p>{words.byFile(settings.set_by_file)}</p>}
      <p ref={state} tabIndex={-1}>
        {on ? text.on : text.off}
      </p>
      {!may && <p>{words.cannot}</p>}
      {/* Turning it off is rarely right, so it is folded away. Turning it on is not. */}
      {on && may ? (
        <Advanced count={1} open={open}>
          {form}
        </Advanced>
      ) : (
        form
      )}
      {file.word !== undefined && <p role="status">{file.word}</p>}
    </>
  );
};
