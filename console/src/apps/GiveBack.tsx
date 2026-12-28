import { useRef, useState } from "react";
import type { Answer } from "../api/client.ts";
import { useApi } from "../api/organization.ts";
import { type Read, readAgain } from "../api/read.ts";
import { Field, Form } from "../kit/Form.tsx";
import { ProblemError } from "../lib/problem.ts";
import { useKept } from "../save/use-kept.ts";
import { words } from "./GiveBack.words.ts";

const AT = "oidc.redirect_addresses";

/**
 * The address that an app shows on its settings page, to be given back to it. Not every app shows
 * one, and the first try finds it then.
 */
export const GiveBack = ({
  read,
  app,
}: {
  read: Read<Answer<"get", "/apps/{app}">>;
  app: { id: string; title: string };
}) => {
  const api = useApi();
  // A new host takes a sign-in from the last minutes, and what was pasted is there after it.
  const [typed, setTyped] = useKept(`app.${app.id}.address`);
  const [added, setAdded] = useState<string>();
  /** What stands in the field now, also once an answer has come. */
  const field = useRef(typed);
  field.current = typed;
  const add = async () => {
    const address = typed.trim();
    if (address === "") {
      const title = words.none;
      throw new ProblemError({ code: "value_missing", title, detail: "", field: AT });
    }
    // It only ever adds, to what is there now.
    const now = await read.fresh();
    const all = now.value.oidc?.redirect_addresses ?? [];
    if (!all.includes(address)) {
      const oidc = { redirect_addresses: [...all, address] };
      await api.patch("/apps/{app}", { app: app.id }, { oidc }, { version: now.version });
      readAgain();
    }
    setAdded(address);
    // The next one that they typed meanwhile stays.
    if (field.current.trim() === address) setTyped("");
  };
  return (
    <div className="stack-tight">
      <Form
        label={words.form}
        tone="plain"
        submit={{ label: words.add, busyLabel: words.adding, action: add }}
      >
        <Field
          name={AT}
          label={words.asks(app.title)}
          help={words.help}
          value={typed}
          onChange={setTyped}
          mono
        />
      </Form>
      <p role="status">{added === undefined ? "" : words.added(added)}</p>
    </div>
  );
};
