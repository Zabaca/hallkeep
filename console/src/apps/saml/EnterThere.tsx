import { useEffect, useRef, useState } from "react";
import type { Answer } from "../../api/client.ts";
import { useApi } from "../../api/organization.ts";
import { readAgain } from "../../api/read.ts";
import { ActionButton } from "../../kit/Button.tsx";
import { moveFocus } from "../../lib/focus.ts";
import { PutInto, PutNotes } from "../PutInto.tsx";
import type { Told } from "../told.ts";
import { words } from "./EnterThere.words.ts";

type Note = Answer<"get", "/templates/{template}">["notes"][number];

/**
 * What to put into an app that trusts a certificate, in its words. `notes` are what the API says of the
 * organization's certificate, where this is shown before the app is there.
 */
export const EnterThere = ({ told, notes = [] }: { told: Told; notes?: readonly Note[] }) => {
  const api = useApi();
  const [made, setMade] = useState(false);
  const said = useRef<HTMLParagraphElement>(null);
  // The button is gone once it has done its work, so the focus goes to what it says.
  useEffect(() => {
    if (made) moveFocus(said.current);
  }, [made]);
  const has = (code: string) => notes.find((one) => one.code === code);
  const closed = has("saml_key_closed");
  const make = async () => {
    // One made meanwhile is taken: another press would make a second one beside it.
    const login = await api.get("/saml", {});
    if (login.value.keys.length === 0) await api.post("/saml/keys", {}, undefined);
    setMade(true);
    readAgain();
  };
  return (
    <div className="stack-tight">
      {has("no_saml_key") !== undefined && (
        <>
          <p>{words.none(told.title)}</p>
          <ActionButton tone="main" label={words.make} busyLabel={words.making} action={make} />
        </>
      )}
      <p ref={said} tabIndex={-1} role="status">
        {made ? words.made : ""}
      </p>
      {closed !== undefined && (
        <p>
          {closed.detail} {closed.fix}
        </p>
      )}
      {has("saml_two_keys") !== undefined && <p>{words.two}</p>}
      <PutInto told={told} secret={undefined} />
      <PutNotes told={told} />
    </div>
  );
};
