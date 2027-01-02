import { inASentence } from "../apps/when.ts";
import { Breakable } from "../kit/Breakable.tsx";
import { words as saml } from "./Saml.words.ts";
import {
  type Certificate,
  isOfWhoLeft,
  lastDay,
  type Said,
  type Server,
  toRead,
  whoSet,
} from "./saml.ts";
import "../apps/PutInto.css";

const words = saml.on;

/**
 * What a login by SAML believes, with who put it there: read before it is turned on (refusal R69). An admin may have put
 * a certificate of their own beside the server's. Nothing is ticked beforehand.
 */
export const Believed = ({
  server,
  said,
  say,
}: {
  server: Server;
  said: Said;
  say: (said: Said) => void;
}) => (
  <>
    <ul className="put" aria-label={words.list}>
      {toRead(server).map((one) => (
        <li key={one.fingerprint}>
          <p className="put-field">
            <code>
              <Breakable text={one.fingerprint} />
            </code>
          </p>
          <p>
            {one.in_last_try === "signed"
              ? words.signed
              : one.in_last_try === "same_key"
                ? words.sameKey
                : words.unsigned}
          </p>
          <p className="soft">
            {added(server, one)} {saml.certificates.until(lastDay(one.ends_at))}
          </p>
          {one.key_may_be_known && (
            <p>
              <b>{saml.certificates.marked}</b>
            </p>
          )}
          {isOfWhoLeft(server, one.added_by, one.added_on_word_of) && <p>{words.keyOfLeft}</p>}
          {one.is_authority && <p>{words.authority}</p>}
          {one.in_last_try === "nothing" && (
            <label className="check">
              <input
                type="checkbox"
                checked={said.kept.includes(one.fingerprint)}
                onChange={(event) => {
                  const others = said.kept.filter((kept) => kept !== one.fingerprint);
                  say({
                    ...said,
                    kept: event.target.checked ? [...others, one.fingerprint] : others,
                  });
                }}
              />
              <b>{words.stays}</b>
            </label>
          )}
        </li>
      ))}
      <li>
        <p className="put-field">
          <code>
            <Breakable text={server.sign_in_address ?? ""} />
          </code>
        </p>
        <p>{words.address}</p>
        <p className="soft">
          {words.set(
            whoSet(server, server.sign_in_set_by, server.sign_in_set_on_word_of),
            inASentence(server.sign_in_set_at ?? ""),
          )}
          {isLater(server, server.sign_in_is_new)}
        </p>
        {isOfWhoLeft(server, server.sign_in_set_by, server.sign_in_set_on_word_of) && (
          <p>{words.addressOfLeft}</p>
        )}
      </li>
    </ul>
    {server.last_try?.name_is_address === true && (
      <label className="check">
        <input
          type="checkbox"
          checked={said.addresses}
          onChange={(event) => say({ ...said, addresses: event.target.checked })}
        />
        <b>{words.addresses}</b>
      </label>
    )}
  </>
);

/** Where it never was on, all of it is new, and to say so of each says nothing. */
const isLater = (server: Server, isNew: boolean) =>
  isNew && server.turned_on_at !== null ? ` ${words.later}` : "";

const added = (server: Server, one: Certificate) =>
  words.added(whoSet(server, one.added_by, one.added_on_word_of), inASentence(one.added_at ?? "")) +
  isLater(server, one.is_new);
