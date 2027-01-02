import { useRef, useState } from "react";
import { useApi, useOrganization } from "../api/organization.ts";
import { type Read, readAgain } from "../api/read.ts";
import { Section } from "../app/Page.tsx";
import { Choice } from "../apps/Choice.tsx";
import { inASentence, theDate } from "../apps/when.ts";
import { Breakable } from "../kit/Breakable.tsx";
import { ActionButton, Button } from "../kit/Button.tsx";
import { Field } from "../kit/Form.tsx";
import { moveFocus } from "../lib/focus.ts";
import { ProblemError } from "../lib/problem.ts";
import { say } from "../lib/say.ts";
import type { Login } from "./outside.ts";
import { words as saml } from "./Saml.words.ts";
import { afterTaking, type Certificate, type Change, withOneMore, without } from "./saml.ts";
import "../apps/PutInto.css";

const words = saml.certificates;

/** What the API says of them, in sentences that stand as they are. */
const NOTES = ["certificate_not_used", "same_key", "certificate_ends"];

type Why = "" | "replaced" | "key_may_be_known";

const wrong = (title: string) => new ProblemError({ code: "value_missing", title, detail: "" });

/**
 * The certificates that answers are taken by. A change is held to the version that the page shows, so that a list
 * from before never takes out what somebody added meanwhile.
 */
export const Certificates = ({
  login,
  read,
  may,
  isInUse,
}: {
  login: Login;
  read: Read<Login>;
  may: boolean;
  /** People sign in by it, or somebody is connected to it. */
  isInUse: boolean;
}) => {
  const api = useApi();
  const organization = useOrganization();
  const [added, setAdded] = useState("");
  const [taking, setTaking] = useState<string | undefined>(undefined);
  const box = useRef<HTMLDivElement>(null);
  const server = login.saml;
  if (server === null) return null;
  const send = async (change: Change, done: string) => {
    const at = { outside_login: login.id };
    const sent = api.patch("/outside-logins/{outside_login}", at, change, {
      version: read.version,
    });
    await sent.catch(async (thrown) => {
      // Somebody else may have changed the list meanwhile, which the API says in more ways than one. So it is read
      // again whatever was said, and the next press is on what stands there now.
      await readAgain();
      throw thrown;
    });
    say(done);
    await readAgain();
  };
  const add = async () => {
    if (added.trim() === "") throw wrong(words.none);
    await send(withOneMore(server, added), words.addedNow);
    setAdded("");
  };
  const isOnly = server.certificates.length === 1;
  const ownerAdds = isInUse && organization.role !== "owner";
  /** What is to be known before this one goes, by why it goes. */
  const before = (one: Certificate, why: Why): string | undefined => {
    const after = afterTaking(login, one, why);
    if (after.isEmpty) return ownerAdds ? words.onlyOwnerAdds : undefined;
    if (after.isUnsigned) return words.staysUnsigned;
    if (after.isOlder) return why === "key_may_be_known" ? words.knownOlder : words.staysOlder;
    return after.isUnshown ? words.staysUnshown : undefined;
  };
  return (
    <div ref={box}>
      <Section title={words.title}>
        <ul className="put" aria-label={words.title}>
          {server.certificates.map((one) => (
            <li key={one.fingerprint}>
              <Told one={one} />
              {may &&
                (login.enabled && isOnly ? (
                  <p className="soft">{words.last}</p>
                ) : taking === one.fingerprint ? (
                  <Take
                    one={one}
                    warning={(why) => before(one, why)}
                    take={async (why) => {
                      // The row goes, so the focus goes to the top of the list.
                      const thing = box.current?.closest<HTMLElement>(".leaf-thing");
                      await send(without(server, one.fingerprint, why), words.taken);
                      setTaking(undefined);
                      moveFocus(thing);
                    }}
                    keep={() => setTaking(undefined)}
                  />
                ) : (
                  <div className="buttons">
                    <Button
                      tone="danger"
                      aria-label={words.takeSaid(one.fingerprint)}
                      onClick={() => setTaking(one.fingerprint)}
                    >
                      {words.take}
                    </Button>
                  </div>
                ))}
            </li>
          ))}
        </ul>
        {login.notes
          .filter((note) => NOTES.includes(note.code))
          .map((note) => (
            <p key={`${note.code} ${note.detail}`}>{note.detail}</p>
          ))}
        {may &&
          (ownerAdds ? (
            <p>{words.ownerAdds}</p>
          ) : (
            <details>
              <summary>{words.one}</summary>
              <div className="stack-tight">
                <p>{words.warning}</p>
                <Field
                  name="saml.certificates"
                  label={words.field}
                  help={words.fieldHelp}
                  value={added}
                  onChange={setAdded}
                  multiline
                  mono
                />
                <ActionButton label={words.add} busyLabel={words.adding} action={add} />
              </div>
            </details>
          ))}
        <p className="soft">{words.next}</p>
      </Section>
    </div>
  );
};

const Told = ({ one }: { one: Certificate }) => {
  const over = Date.parse(one.ends_at) <= Date.now();
  return (
    <>
      <p className="put-field">
        <code>
          <Breakable text={one.fingerprint} />
        </code>
      </p>
      <p className="soft">
        {one.last_signed_at === null
          ? words.unsigned
          : words.signed(inASentence(one.last_signed_at))}{" "}
        {(over ? words.ended : words.until)(theDate(one.ends_at))}
        {one.added_at !== null && ` ${words.added(theDate(one.added_at))}`}
      </p>
    </>
  );
};

/** Why it goes. Nothing is ticked beforehand: the one signs nobody out, and the other one everybody. */
const Take = ({
  one,
  warning,
  take,
  keep,
}: {
  one: Certificate;
  warning: (why: Why) => string | undefined;
  take: (why: Exclude<Why, "">) => Promise<void>;
  keep: () => void;
}) => {
  const [why, setWhy] = useState<Why>("");
  const said = warning(why);
  const note = { "": undefined, replaced: words.replacedNote, key_may_be_known: words.knownNote };
  return (
    <div className="stack-tight">
      <p>{words.takeTitle(one.fingerprint)}</p>
      <Choice<Why>
        name="saml.taken_because"
        legend={words.why}
        value={why}
        onChange={setWhy}
        note={note[why]}
        options={[
          { id: "replaced", label: words.replaced },
          { id: "key_may_be_known", label: words.known },
        ]}
      />
      {said !== undefined && (
        <p>
          <b>{said}</b>
        </p>
      )}
      <ActionButton
        tone="danger"
        label={words.takeIt}
        busyLabel={words.taking}
        action={async () => {
          if (why === "") throw wrong(words.noWhy);
          await take(why);
        }}
      >
        <Button tone="main" onClick={keep}>
          {words.keep}
        </Button>
      </ActionButton>
    </div>
  );
};
