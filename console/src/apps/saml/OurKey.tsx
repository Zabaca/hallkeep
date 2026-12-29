import { useEffect, useRef, useState } from "react";
import type { Answer } from "../../api/client.ts";
import { useApi } from "../../api/organization.ts";
import { readAgain } from "../../api/read.ts";
import { ActionButton } from "../../kit/Button.tsx";
import { moveFocus } from "../../lib/focus.ts";
import { words } from "./OurKey.words.ts";

export type Note = Answer<"get", "/saml">["notes"][number];

/**
 * What is to be known of the organization's certificate before it goes into an app, by the API's notes, and
 * the way to make the first one.
 */
export const OurKey = ({ app, notes }: { app: string; notes: readonly Note[] }) => {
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
    <>
      {has("no_saml_key") !== undefined && (
        <>
          <p>{words.none(app)}</p>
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
    </>
  );
};
