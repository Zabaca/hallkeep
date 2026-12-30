import { useRef, useState } from "react";
import { useApi } from "../../api/organization.ts";
import type { Read } from "../../api/read.ts";
import { Field } from "../../kit/Form.tsx";
import { ProblemError } from "../../lib/problem.ts";
import { SavingForm } from "../../save/SavingForm.tsx";
import { useSaving } from "../../save/use-saving.ts";
import { words } from "./Accounts.words.ts";
import type { Provisioning } from "./looked.ts";

/** The token is not among them: only that one was typed is kept, so that the form can say so. */
const fieldsOf = (is: Provisioning) => ({
  address: is.connection?.address ?? "",
  token_typed: "",
});

/** What the draft is kept under. */
export const draftOf = (app: string) => `provisioning.${app}`;

const wrong = (field: string, title: string) =>
  new ProblemError({ code: "value_missing", title, detail: "", field });

const none = { value: "", at: "" };

/** Where an app has its accounts, and the token for them. The app is asked before anything is kept. */
export const ConnectionForm = ({
  is,
  read,
  onKept,
}: {
  is: Provisioning;
  read: Read<Provisioning>;
  onKept: (is: Provisioning) => Promise<unknown>;
}) => {
  const api = useApi();
  const app = is.app;
  const connected = is.connection?.address ?? "";
  /** With the address that was kept when it was typed: whatever somebody else saves then does not get it. */
  const [token, setToken] = useState(none);
  const saves = useRef(0);
  const saving = useSaving({
    name: draftOf(app.id),
    read,
    value: is,
    fields: fieldsOf,
    send: async (changes, version, there) => {
      saves.current += 1;
      const kept = there.connection?.address ?? "";
      const typed = changes.token_typed !== undefined;
      if (typed && token.value === "") throw wrong("token", words.tokenAgain);
      if (typed && token.at !== kept) {
        setToken(none);
        throw wrong("token", words.tokenMoved);
      }
      // A token never goes without the address that they see: the program tries it before it looks at the version, and
      // would try it at whatever address somebody else has saved meanwhile.
      const address = (changes.address ?? kept).trim();
      const body = typed ? { address, token: token.value.trim() } : { address };
      const got = await api.patch("/apps/{app}/provisioning", { app: app.id }, body, { version });
      setToken(none);
      await onKept(got.value);
      return got;
    },
  });
  const typed = saving.field("token_typed");
  const address = saving.field("address").value.trim();
  const forgets = is.known > 0 && address !== "" && address !== connected;
  /** With nothing typed there is nothing to try, and the form would say that it is saved. */
  const save = async () => {
    const isNew = is.connection === null;
    if (saving.field("address").value.trim() === "") throw wrong("address", words.addressMissing);
    if (typed.value === "" && (isNew || !saving.unsaved)) throw wrong("token", words.tokenMissing);
    await saving.save();
  };
  return (
    <SavingForm
      saving={{
        ...saving,
        save,
        undo: () => {
          saving.undo();
          setToken(none);
        },
      }}
      label={words.form(app.title)}
      submit={words.submit}
      busy={words.busy(app.title)}
      labels={words.labels}
    >
      <p>{words.help(app.title)}</p>
      <Field
        {...saving.field("address")}
        label={words.labels.address}
        help={words.addressHelp}
        mono
      />
      <Field
        name="token"
        type="password"
        autoComplete="off"
        label={words.labels.token_typed}
        help={
          typed.value !== "" && token.value === ""
            ? `${words.tokenAgain}.`
            : connected === ""
              ? words.tokenHelp
              : words.tokenKept
        }
        value={token.value}
        onChange={(value) => {
          setToken({ value, at: token.value === "" ? connected : token.at });
          typed.onChange(value === "" ? "" : `typed ${saves.current}`);
        }}
      />
      {forgets && <p role="status">{words.forgets(is.app.title, is.known)}</p>}
    </SavingForm>
  );
};
