import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { type Read, useRead } from "../api/read.ts";
import { addressIn } from "../app/areas.ts";
import { Thing } from "../app/Page.tsx";
import { Field } from "../kit/Form.tsx";
import { replaceAddress } from "../lib/address-bar.ts";
import { SavingForm } from "../save/SavingForm.tsx";
import { useSaving } from "../save/use-saving.ts";
import { words as text } from "./Naming.words.ts";
import { useFileWord } from "./use-file-word.ts";
import { words } from "./words.ts";

type Organization = Answer<"get", "">;

export const Naming = () => {
  const settings = useRead("", {});
  return (
    <Thing
      of={settings.load}
      kind={words.title}
      title={() => words.groups.name}
      under={(it) => text.now(it.title, it.name)}
    >
      {(it) => <Names settings={it} read={settings} />}
    </Thing>
  );
};

const Names = ({ settings, read }: { settings: Organization; read: Read<Organization> }) => {
  const api = useApi();
  const organization = useOrganization();
  const file = useFileWord();
  const saving = useSaving({
    name: "organization.name",
    read,
    value: settings,
    fields: (it) => ({ title: it.title, name: it.name }),
    send: async (changes, version) => {
      const got = file.heard(await api.patch("", {}, changes, { version }));
      // The console's address holds the short name, so it goes where the organization is now.
      if (got.value.name !== organization.name) {
        const page = organization.customerOf ? "organization" : "settings";
        replaceAddress(`${addressIn(got.value.name, page)}?open=setting.name`);
      }
      return got;
    },
  });
  if (!organization.may("change_organization")) return <p>{words.cannot}</p>;

  const title = saving.field("title");
  const name = saving.field("name");
  return (
    <>
      {settings.set_by_file !== null && <p>{words.byFile(settings.set_by_file)}</p>}
      <SavingForm
        saving={saving}
        label={text.form}
        submit={words.save}
        busy={words.busy}
        labels={{ title: text.title, name: text.name }}
      >
        <Field {...title} label={text.title} help={text.titleHelp} />
        <Field {...name} label={text.name} help={text.nameHelp} mono />
        {saving.unsaved && (
          <div className="effect" role="status">
            <h3>{words.does}</h3>
            {title.value !== settings.title && <p>{text.effect.title(title.value)}</p>}
            {name.value !== settings.name && <p>{text.effect.name(name.value)}</p>}
          </div>
        )}
      </SavingForm>
      {file.word !== undefined && <p role="status">{file.word}</p>}
    </>
  );
};
