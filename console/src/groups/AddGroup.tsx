import { useState } from "react";
import { useApi } from "../api/organization.ts";
import type { components } from "../api/schema.ts";
import { thingId } from "../app/areas.ts";
import { Handle, Thing } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { Field } from "../kit/Form.tsx";
import { ready } from "../lib/load.ts";
import { ProblemError, toProblem } from "../lib/problem.ts";
import { SavingForm } from "../save/SavingForm.tsx";
import { useAdding } from "../save/use-saving.ts";
import { words } from "./groups.words.ts";
import { shortName } from "./short-name.ts";

const text = words.adding;

export default function AddGroup() {
  const api = useApi();
  const { show, close } = useOpen();
  /** The group that has the short name that was asked for. */
  const [there, setThere] = useState<components["schemas"]["Group"]>();
  const adding = useAdding({
    name: "new-group",
    empty: { title: "", name: "" },
    // The short name follows the title until somebody writes one.
    send: async ({ title, name }, once) => {
      const short = name === "" ? shortName(title) : name;
      try {
        return await api.post("/groups", {}, { title, name: short }, { once });
      } catch (thrown) {
        const problem = toProblem(thrown);
        if (problem.code !== "name_taken") throw thrown;
        const found = await api.get("/groups/{group}", { group: short }).catch(() => undefined);
        setThere(found?.value);
        // Said where they typed: the short name is made of the title unless they wrote one.
        const field = name === "" ? "title" : "name";
        throw new ProblemError({ ...problem, field, faults: undefined });
      }
    },
    onMade: (group) => show(thingId("group", group.id)),
  });
  const title = adding.field("title");
  const name = adding.field("name");
  return (
    <Thing of={ready(null)} kind={words.kind} title={() => text.title} under={() => text.detail}>
      {() => (
        <SavingForm
          saving={adding}
          cancel={() => {
            adding.undo();
            close();
          }}
          label={text.form}
          submit={text.submit}
          busy={text.busy}
          labels={{ title: text.name, name: text.short }}
        >
          <Field {...title} label={text.name} />
          <Field
            {...name}
            value={name.value === "" ? shortName(title.value) : name.value}
            label={text.short}
            help={text.shortHelp}
            mono
          />
          {there !== undefined && there.name === (name.value || shortName(title.value)) && (
            <p>
              {text.there} <Handle kind="group" id={there.id} name={there.title} />
            </p>
          )}
        </SavingForm>
      )}
    </Thing>
  );
}
