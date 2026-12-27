import type { Answer, Got } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import type { Read } from "../api/read.ts";
import { Advanced } from "../kit/Advanced.tsx";
import { CopyAs } from "../kit/CopyAs.tsx";
import { Field } from "../kit/Form.tsx";
import { Values } from "../kit/Values.tsx";
import { ready } from "../lib/load.ts";
import { SavingForm } from "../save/SavingForm.tsx";
import { useWasKept } from "../save/use-kept.ts";
import { useSaving } from "../save/use-saving.ts";
import { words } from "./groups.words.ts";

type Group = Answer<"get", "/groups/{group}">;

const text = words.settings;

/** Its names, held to the version. An outside id that was set through the API is shown and kept. */
export const GroupSettings = ({ group, read }: { group: Group; read: Read<Group> }) => {
  const may = useOrganization().may("manage_groups");
  const open = useWasKept(`group.${group.id}`);
  return (
    <Advanced count={3} unusual={group.external_id === null ? 0 : 1} open={open}>
      {may ? (
        <Naming group={group} read={read} />
      ) : (
        <Values
          label={text.form}
          of={ready([
            { label: text.title, value: group.title },
            { label: text.short, value: group.name },
            {
              label: text.outside,
              value: group.external_id ?? text.none,
              unusual: group.external_id !== null,
            },
          ])}
        />
      )}
      <CopyAs command={text.copy(group.name)} />
    </Advanced>
  );
};

const Naming = ({ group, read }: { group: Group; read: Read<Group> }) => {
  const api = useApi();
  const saving = useSaving({
    name: `group.${group.id}`,
    read,
    value: group,
    fields: (it) => ({ title: it.title, name: it.name, external_id: it.external_id ?? "" }),
    send: async (changes, version): Promise<Got<Group>> => {
      const { external_id, ...rest } = changes;
      // An emptied field takes the outside id away.
      const body = external_id === undefined ? rest : { ...rest, external_id: external_id || null };
      return api.patch("/groups/{group}", { group: group.id }, body, { version });
    },
  });
  return (
    <SavingForm
      saving={saving}
      label={text.form}
      submit={text.save}
      busy={text.busy}
      labels={{ title: text.title, name: text.short, external_id: text.outside }}
    >
      <Field {...saving.field("title")} label={text.title} />
      <Field {...saving.field("name")} label={text.short} help={text.shortHelp} mono />
      <Field {...saving.field("external_id")} label={text.outside} help={text.outsideHelp} mono />
    </SavingForm>
  );
};
