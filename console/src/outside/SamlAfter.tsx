import { Fragment } from "react";
import { useOrganization } from "../api/organization.ts";
import { useRead } from "../api/read.ts";
import { addressIn, thingId } from "../app/areas.ts";
import type { Login } from "./outside.ts";
import { words as saml } from "./Saml.words.ts";
import { type Others, stillAt } from "./saml.ts";

const words = saml.certificates.still;

/** What the answer said that took a certificate away since others may have its key. */
export type After = { others: Others | undefined; unread: string | undefined; rest: string };

export const afterOneWent = (login: Login): After | undefined => {
  const said = (code: string) => login.notes.find((note) => note.code === code)?.detail;
  const rest = said("key_was_known");
  const others = login.key_still_at;
  const unread = others === undefined ? said("key_at_others") : undefined;
  return rest === undefined ? undefined : { others, unread, rest };
};

/**
 * Where that key still counts comes first, since something is to be done about it. It is read again when somebody
 * comes back from there, and a login whose certificate went is named no more.
 */
export const AfterOneWent = ({ of: { others: then = [], unread, rest } }: { of: After }) => {
  const all = useRead("/outside-logins", {}).load;
  const others = all.state === "ready" ? stillAt(then, all.value.logins) : then;
  return (
    <>
      {unread !== undefined && (
        <p>
          <b>{unread}</b>
        </p>
      )}
      <Still at={others.filter((one) => one.enabled)} then={words.on} />
      <Still at={others.filter((one) => !one.enabled)} then={words.off} />
      {others.length > 0 && <p>{words.tab}</p>}
      <p>{rest}</p>
    </>
  );
};

/** Each opens in a tab of its own: nothing says this again, and there may be another one to go to. */
const Still = ({ at, then }: { at: Others; then: string }) => {
  const settings = addressIn(useOrganization().name, "settings");
  if (at.length === 0) return null;
  return (
    <p>
      <b>
        {words.at}
        {at.map(({ id, title }, place) => (
          <Fragment key={id}>
            {place > 0 && (place === at.length - 1 ? words.and : ", ")}
            <a href={`${settings}?open=${thingId("outside", id)}`} target="_blank" rel="noopener">
              {title}
            </a>
          </Fragment>
        ))}
        {then}
      </b>
    </p>
  );
};
