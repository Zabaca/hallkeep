import { useEffect, useRef, useState } from "react";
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
import { mayBeKey } from "./pasted.ts";
import { words as saml } from "./Saml.words.ts";
import { type After, afterOneWent } from "./SamlAfter.tsx";
import {
  type Certificate,
  type Change,
  lastDay,
  markedInstead,
  type Why,
  warningOf,
  withOneMore,
  without,
} from "./saml.ts";
import "../apps/PutInto.css";

const words = saml.certificates;

/** What the API says of them, in sentences that stand as they are. */
const NOTES = ["certificate_not_used", "same_key", "certificate_ends"];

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
  onAfter,
}: {
  login: Login;
  read: Read<Login>;
  may: boolean;
  /** People sign in by it, or somebody is connected to it. */
  isInUse: boolean;
  /** What is still to be done after one went, such as at another login with the same key. */
  onAfter: (said: After | undefined) => void;
}) => {
  const api = useApi();
  const organization = useOrganization();
  const [added, setAdded] = useState("");
  const [taking, setTaking] = useState<string | undefined>(undefined);
  const [isGoing, setIsGoing] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const server = login.saml;
  if (server === null) return null;
  const send = async (change: Change, done: string) => {
    const at = { outside_login: login.id };
    const sent = api.patch("/outside-logins/{outside_login}", at, change, {
      version: read.version,
    });
    onAfter(undefined);
    const { value } = await sent.catch(async (thrown) => {
      // Somebody else may have changed the list meanwhile, which the API says in more ways than one. So it is read
      // again whatever was said, and the next press is on what stands there now.
      await readAgain();
      throw thrown;
    });
    say(done);
    onAfter(afterOneWent(value));
    await readAgain();
  };
  const add = async () => {
    if (added.trim() === "") throw wrong(words.none);
    const change = onlyIfCertificate(() => withOneMore(server, added));
    await send(change, words.addedNow);
    setAdded("");
  };
  /** What may be a private key does not stay in the box either. */
  const onlyIfCertificate = (made: () => Change): Change => {
    try {
      return made();
    } catch (thrown) {
      if (mayBeKey(added)) setAdded("");
      throw thrown;
    }
  };
  const isOnly = server.certificates.length === 1;
  const ownerAdds = isInUse && organization.role !== "owner";
  // Somebody else took it away while it was asked about here, so what was asked went with its row.
  const wentMeanwhile =
    !isGoing &&
    taking !== undefined &&
    !server.certificates.some((one) => one.fingerprint === taking);
  /** The button that was pressed stood where the question is, and stands there again after it. */
  const keep = (fingerprint: string) => {
    setTaking(undefined);
    requestAnimationFrame(() => {
      const name = words.takeSaid(fingerprint);
      const all = box.current?.querySelectorAll("button") ?? [];
      moveFocus([...all].find((button) => button.getAttribute("aria-label") === name));
    });
  };
  return (
    <div ref={box}>
      <Section title={words.title}>
        {wentMeanwhile && <p role="alert">{words.goneAlready(taking)}</p>}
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
                    warning={(why) => warningOf(login, one, why, ownerAdds)}
                    instead={(why) => markedInstead(server, one, why)}
                    take={async (why) => {
                      // The row goes, so the focus goes to the top of the list.
                      const thing = box.current?.closest<HTMLElement>(".leaf-thing");
                      setIsGoing(true);
                      try {
                        await send(without(server, one.fingerprint, why), words.taken);
                        setTaking(undefined);
                      } finally {
                        setIsGoing(false);
                      }
                      moveFocus(thing);
                    }}
                    keep={() => keep(one.fingerprint)}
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
          : (one.signs_people_in ? words.signed : words.signedTry)(
              inASentence(one.last_signed_at),
            )}{" "}
        {(over ? words.ended : words.until)(lastDay(one.ends_at))}
        {one.added_at !== null && ` ${words.added(theDate(one.added_at))}`}
      </p>
      {one.key_may_be_known && (
        <p>
          <b>{words.marked}</b>
        </p>
      )}
    </>
  );
};

/** Why it goes. Nothing is ticked beforehand: the one signs nobody out, and the other one everybody. */
const Take = ({
  one,
  warning,
  instead,
  take,
  keep,
}: {
  one: Certificate;
  warning: (why: Why) => string | undefined;
  /** The fingerprints of those that may be meant instead. */
  instead: (why: Why) => readonly string[];
  take: (why: Exclude<Why, "">) => Promise<void>;
  keep: () => void;
}) => {
  const [why, setWhy] = useState<Why>("");
  const said = warning(why);
  const marked = instead(why);
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => moveFocus(box.current), []);
  const note = { "": undefined, replaced: words.replacedNote, key_may_be_known: words.knownNote };
  return (
    <div className="stack-tight" ref={box} tabIndex={-1}>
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
      {marked.length > 0 && (
        <p>
          <b>{words.notMarked(marked)}</b>
        </p>
      )}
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
