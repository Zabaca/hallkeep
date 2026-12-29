import { useEffect, useRef, useState } from "react";
import type { Answer } from "../../api/client.ts";
import { useApi } from "../../api/organization.ts";
import type { Read } from "../../api/read.ts";
import { Field } from "../../kit/Form.tsx";
import { Becomes, type Change as Correction, Plan, Was } from "../../kit/Plan.tsx";
import { ProblemView } from "../../kit/ProblemView.tsx";
import { moveFocus } from "../../lib/focus.ts";
import { ready } from "../../lib/load.ts";
import { ProblemError } from "../../lib/problem.ts";
import { useAction } from "../../lib/use-action.ts";
import { SavingForm } from "../../save/SavingForm.tsx";
import { type FieldOf, useSaving } from "../../save/use-saving.ts";
import { Tick } from "../Tick.tsx";
import { words } from "./Change.words.ts";
import { changeOf, type Differs, differs, heldOf, readOver, type Saml } from "./changing.ts";
import { Basics, Rarer } from "./Fields.tsx";
import { Found } from "./Found.tsx";

type AppInFull = Answer<"get", "/apps/{app}">;
type Checked = Answer<"post", "/apps/{app}/saml/check">;

/** What a change would do, as it was asked: of these values, over this version, with or without that word. */
interface Seen {
  values: string;
  version: string | undefined;
  apart: boolean;
  was: Saml;
  does: Checked;
}

/** Where the API's notes on a change stand: at the line that brings them. */
const AT: Record<string, Differs["id"]> = {
  saml_names_changed: "naming",
  another_account_over: "addresses",
  saml_names_meet: "addresses",
  saml_id_shared: "id",
  saml_answered_anyway: "anyway",
};
/** Those that say who can sign in no more. */
const WHO_WAITS = ["another_account_over", "saml_names_meet"];
/** Those that are over when it is said that the app is another account. */
const OF_ACCOUNTS = ["another_account_over", "saml_id_shared"];

/**
 * How an app is connected, to be changed. Nothing is saved before somebody has seen what it does: people can
 * be somebody else in the app from then on.
 */
export const Change = ({
  read,
  app,
  saml,
}: {
  read: Read<AppInFull>;
  app: AppInFull;
  saml: Saml;
}) => {
  const api = useApi();
  const params = { app: app.id };
  const [seen, setSeen] = useState<Seen>();
  // What the API says of a change that was made.
  const [done, setDone] = useState<readonly string[]>();
  const box = useRef<HTMLDivElement>(null);
  const after = useRef<HTMLDivElement>(null);
  const asking = useAction();

  const saving = useSaving({
    name: `saml.${app.id}`,
    read,
    value: app,
    fields: (now) => heldOf(now.saml ?? saml),
    send: async (changes, version) => {
      // It is tried again over what somebody else made of it, which nobody here has seen.
      if (version !== seen?.version) {
        throw new ProblemError({ code: "version_moved", title: words.moved, detail: "" });
      }
      const word = seen.apart ? { another_account: true } : {};
      const body = { saml: { ...changeOf(saml, changes), ...word } };
      const got = await api.patch("/apps/{app}", params, body, { version });
      const said = got.value.notes.filter((one) => one.code in AT);
      setSeen(undefined);
      setDone(said.filter((one) => one.code !== "saml_answered_anyway").map((one) => one.detail));
      return got;
    },
  });
  const { field, values } = saving;
  const typed = JSON.stringify(values);

  const look = async (apart: boolean) => {
    setDone(undefined);
    const change = changeOf(saml, values);
    if (Object.keys(change).length === 0) {
      throw new ProblemError({ code: "value_missing", title: words.nothing, detail: "" });
    }
    const body = { saml: { ...change, ...(apart ? { another_account: true } : {}) } };
    const { value } = await api.post("/apps/{app}/saml/check", params, body);
    setSeen({ values: typed, version: read.version, apart, was: saml, does: value });
  };

  // What somebody else changed is in the fields as well, so this is asked first.
  const moved = seen !== undefined && seen.version !== read.version;
  const shown = seen !== undefined && !moved && seen.values === typed;
  useEffect(() => {
    if (shown) moveFocus(box.current);
  }, [shown]);
  useEffect(() => {
    if (done !== undefined) moveFocus(after.current);
  }, [done]);

  const of = {
    id: field("id"),
    addresses: field("addresses"),
    numbers: field("numbers"),
    naming: field("naming"),
    attributes: field("attributes"),
    signed: field("signed"),
    checks: field("checks"),
    certificates: field("certificates"),
    anyway: field("anyway"),
  };
  return (
    <div className="stack-tight">
      <SavingForm
        saving={{ ...saving, save: () => look(false) }}
        label={words.form}
        submit={words.look}
        busy={words.looking}
        labels={words.labels}
        tone="plain"
      >
        <Basics of={of} onId={() => {}} />
        <Rare app={app.name} saml={saml} />
        <Rarer
          of={of}
          certificates={
            <>
              <Kept {...field("kept")} />
              <Field
                {...of.certificates}
                name="saml.certificates"
                label={words.added}
                help={words.addedHelp}
                multiline
                mono
              />
            </>
          }
        />
        <details className="quiet-details">
          <summary>{words.readAgain}</summary>
          <Found
            ours={app.saml_settings ?? undefined}
            help={words.readHelp}
            fill={(said) => {
              for (const [name, value] of Object.entries(readOver(said, values))) {
                field(name as "id").onChange(value as string);
              }
            }}
          />
        </details>
      </SavingForm>
      {moved && (
        <p role="alert" className="soft">
          {words.moved}
        </p>
      )}
      {shown && (
        <section ref={box} tabIndex={-1} className="stack-tight" aria-label={words.what}>
          {(seen.apart || seen.does.notes.some((one) => OF_ACCOUNTS.includes(one.code))) && (
            <Tick
              name="apart"
              // Until the answer is there, what was pressed.
              value={asking.busy ? !seen.apart : seen.apart}
              onChange={(apart) => asking.run(() => look(apart))}
              label={words.apart}
              note={words.apartNote}
            />
          )}
          {asking.problem !== undefined && <ProblemView problem={asking.problem} />}
          <Plan
            of={ready(corrections(app.title, seen))}
            apply={{ label: yes(app.title, seen), busyLabel: words.saving, action: saving.save }}
            refuse={{
              label: words.leave,
              busyLabel: words.leave,
              action: async () => {
                setSeen(undefined);
                saving.undo();
              },
            }}
          />
        </section>
      )}
      {done !== undefined && (
        <div ref={after} tabIndex={-1} role="status" className="stack-tight">
          <p>{words.done(app.title)}</p>
          {done.map((one) => (
            <p key={one}>{one}</p>
          ))}
        </div>
      )}
    </div>
  );
};

/** Each line of what differs, with what the API says of it, and who loses something by it. */
const corrections = (app: string, { was, does }: Seen): Correction[] => {
  const lines = differs(was, does.saml);
  const [first] = lines;
  return lines.map((line) => {
    // A note stands somewhere also when its line is not among them.
    const its = does.notes.filter(({ code }) => {
      const at = AT[code];
      return lines.some((one) => one.id === at) ? at === line.id : line === first;
    });
    const said = its.map((one) => one.detail);
    const people = its.find((one) => one.code === "saml_names_changed");
    // Its first sentence says how many, and is what is ticked.
    const [many, ...rest] = people?.detail.split(/(?<=\.) /) ?? [];
    // Two apps meet by an address or by an id alone.
    const waits = its.some((one) => WHO_WAITS.includes(one.code)) ? does.people_who_would_wait : 0;
    const loses = many ?? (waits > 0 ? `${words.wait(waits)}.` : undefined);
    const effect =
      many === undefined ? [words.effects[line.id], ...said] : [...rest, words.wayBack(app)];
    return {
      id: line.id,
      kind: "change",
      sentence: (
        <>
          {line.label}: <Was>{line.was}</Was> <Becomes>{line.is}</Becomes>
        </>
      ),
      effect: effect.join(" "),
      loses,
    };
  });
};

/** The button says what it does where that is one thing. */
const yes = (app: string, { was, does }: Seen): string => {
  const [only, ...more] = differs(was, does.saml);
  if (only === undefined || more.length > 0) return words.yes.any(app);
  if (only.id === "addresses") return words.yes.addresses;
  if (only.id !== "naming") return words.yes.any(app);
  return does.saml.naming.from === "permanent_id" ? words.yes.permanent_id : words.yes.address;
};

/** The certificates that the app is known to sign with. */
const Kept = ({ value, onChange }: FieldOf<readonly string[]>) => (
  <div className="field">
    <p>
      <b>{words.kept}</b>
    </p>
    <p className="help">{value.length === 0 ? words.none : words.keptHelp}</p>
    {value.map((one) => (
      <div key={one} className="listed">
        <code className="found">{one}</code>
        <button
          type="button"
          className="link-button"
          aria-label={words.removeOf(one)}
          onClick={() => onChange(value.filter((other) => other !== one))}
        >
          {words.remove}
        </button>
      </div>
    ))}
  </div>
);

/** What few apps ask for is shown where it is set, with the command that changes it. */
const Rare = ({ app, saml }: { app: string; saml: Saml }) => {
  const { format, from, within, meant_for } = saml.naming;
  const usual = from === "address" ? "email" : "persistent";
  const set = [
    ...(format === usual ? [] : [{ says: words.format(format), by: "--name-format" }]),
    ...(within === null ? [] : [{ says: words.within(within), by: "--name-within" }]),
    ...(meant_for === null ? [] : [{ says: words.meantFor(meant_for), by: "--name-for" }]),
  ];
  if (set.length === 0) return null;
  return (
    <div className="help">
      {set.map(({ says, by }) => (
        <p key={by}>
          {says} {words.rare}{" "}
          <code>
            hallkeep saml change {app} {by}
          </code>
        </p>
      ))}
    </div>
  );
};
