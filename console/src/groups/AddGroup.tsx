import { useApi } from "../api/organization.ts";
import { thingId } from "../app/areas.ts";
import { Thing } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { Field } from "../kit/Form.tsx";
import { ready } from "../lib/load.ts";
import { SavingForm } from "../save/SavingForm.tsx";
import { useAdding } from "../save/use-saving.ts";
import { words } from "./groups.words.ts";
import { shortName } from "./short-name.ts";

const text = words.adding;

export default function AddGroup() {
  const api = useApi();
  const { show, close } = useOpen();
  const adding = useAdding({
    name: "new-group",
    empty: { title: "", name: "" },
    // The short name follows the title until somebody writes one.
    send: ({ title, name }, once) =>
      api.post("/groups", {}, { title, name: name === "" ? shortName(title) : name }, { once }),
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
        </SavingForm>
      )}
    </Thing>
  );
}
