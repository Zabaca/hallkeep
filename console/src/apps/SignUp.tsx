import { useState } from "react";
import type { Got } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { type Read, readAgain, useRead } from "../api/read.ts";
import { thingId } from "../app/areas.ts";
import { Section, Thing } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { Advanced } from "../kit/Advanced.tsx";
import { ActionButton, Button } from "../kit/Button.tsx";
import { Field } from "../kit/Form.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import { Values } from "../kit/Values.tsx";
import { ready } from "../lib/load.ts";
import { ProblemError } from "../lib/problem.ts";
import { NotShown, SavingForm } from "../save/SavingForm.tsx";
import { useWasKept } from "../save/use-kept.ts";
import { type Saving, useSaving } from "../save/use-saving.ts";
import { useFileWord } from "../settings/use-file-word.ts";
import { AddressList } from "./AddressList.tsx";
import { Choice } from "./Choice.tsx";
import { heldTo } from "./held-to.ts";
import { words } from "./SignUp.words.ts";
import {
  type Fields,
  fieldsOf,
  KNOWN,
  needsOwner,
  opensToAll,
  type SignUp,
  sent,
  summary,
  takes,
  unusualIn,
  whoIn,
} from "./sign-up.ts";
import { Tick } from "./Tick.tsx";

/** What the thing beside an app's page is called. */
const KIND = "app-sign-up";

/** On an app's page: who can sign up to it, and for whoever may change that the way to do it. */
export const SignUpLine = ({ app }: { app: string }) => {
  const { show } = useOpen();
  const may = useOrganization().may("manage_apps");
  const read = useRead("/apps/{app}/sign-up", { app });
  return (
    <Section title={words.kind}>
      <Loaded of={read.load} what={words.kind} rows={1}>
        {(set) => (
          <>
            <p>{summary(set)}</p>
            {may && (
              <div className="buttons">
                <Button onClick={() => show(thingId(KIND, app))}>{words.change}</Button>
              </div>
            )}
          </>
        )}
      </Loaded>
    </Section>
  );
};

/** Beside the list of apps, as `app-sign-up.<id>`. */
export default function SignUpPage({ id: app }: { id: string }) {
  const { show } = useOpen();
  const { caller } = useOrganization();
  const read = useRead("/apps/{app}/sign-up", { app });
  const me = useRead("/people/{person}", { person: caller.id });
  const mine = me.load.state === "ready" ? me.load.value.address : "";
  return (
    <Thing of={read.load} kind={words.kind} title={(set) => set.app.title} under={summary}>
      {(set) => (
        <>
          <p>
            <button type="button" className="link-button" onClick={() => show(thingId("app", app))}>
              {words.backTo(set.app.title)}
            </button>
          </p>
          <Inside key={app} read={read} set={set} mine={mine} />
        </>
      )}
    </Thing>
  );
}

const Inside = ({ read, set, mine }: { read: Read<SignUp>; set: SignUp; mine: string }) => {
  const api = useApi();
  const file = useFileWord();
  const params = { app: set.app.id };
  const name = `${KIND}.${set.app.id}`;
  /** Said once, in the answer to turning it on: whom a letter has gone to. */
  const [invited, setInvited] = useState<string>();
  const kept = useWasKept(name);
  /**
   * Whoever finds, once theirs was refused as old, that somebody else has turned it on or off is told so, and
   * nothing is sent again by itself: a change while it is off would turn it on.
   */
  const fresh = async () => {
    const got = await read.fresh();
    if (got.value.open === set.open) return got;
    const { code, detail, fix, begun, ended } = words.meanwhile;
    throw new ProblemError({ code, title: got.value.open ? begun : ended, detail, fix });
  };
  const change = async (body: object, version: string | undefined): Promise<Got<SignUp>> => {
    const held = version === undefined ? {} : { version };
    const got = file.heard(await api.post("/apps/{app}/sign-up", params, body, held));
    const note = got.value.notes.find((one) => one.code === "owner_is_invited");
    if (note !== undefined) setInvited(note.detail);
    return got;
  };
  const saving = useSaving({
    name,
    read: { ...read, fresh },
    value: set,
    fields: (now) => fieldsOf(now, mine),
    send: (changes, version, there) => change(sent(changes, there, mine), version),
  });
  const { values } = saving;

  /** Turned on with what stands in the form, also where nothing of that is changed. */
  const begin = async () => {
    if (saving.conflicts.length > 0) return;
    await heldTo({ version: read.version, fresh }, async (version) => {
      const got = await change(sent(values, set, mine), version);
      saving.undo();
      read.put(got);
      readAgain();
    });
  };

  return (
    <>
      <WhatIsSo set={set} values={values} />
      {invited !== undefined && <p role="status">{invited}</p>}
      {set.notes.map((note) => (
        <p key={note.code}>
          {note.detail} {note.fix}
        </p>
      ))}
      {set.waiting > 0 && set.notes.length === 0 && set.organization !== null && (
        <p>{words.waiting(set.waiting, set.organization.title)}</p>
      )}
      <SavingForm
        saving={set.open ? saving : { ...saving, save: begin }}
        label={words.form}
        submit={set.open ? words.save : words.begin}
        busy={set.open ? words.saving : words.beginning}
        labels={words.labels}
      >
        <Where saving={saving} set={set} />
        {needsOwner(set, values) && (
          <Field
            {...saving.field("owner")}
            label={words.labels.owner}
            help={words.help.owner}
            type="email"
          />
        )}
        <More saving={saving} set={set} open={kept} />
        {opensToAll(set, values) && <p role="status">{words.opensToAll}</p>}
      </SavingForm>
      {file.word !== undefined && <p role="status">{file.word}</p>}
      {set.open && (
        <div className="stack-tight">
          <p>{set.own ? words.stoppedOwn : words.stopped}</p>
          <ActionButton
            label={words.stop}
            busyLabel={words.stopping}
            action={async () => {
              // Not held to a version: whatever somebody else has set, nobody new is to get in.
              read.put(file.heard(await api.remove("/apps/{app}/sign-up", params)));
              setInvited(undefined);
              readAgain();
            }}
          />
        </div>
      )}
      <NotShown of={set} known={KNOWN} />
    </>
  );
};

/** What comes of it, before anything is pressed: as it is, or as it will be with what stands in the form. */
const WhatIsSo = ({ set, values }: { set: SignUp; values: Fields }) => {
  const own = useOrganization().title;
  const { title } = set.app;
  const into = set.organization?.title ?? `Customers of ${title}`;
  const { domains, waits, own: each } = set.open ? set : values;
  const gets = each
    ? [words.own, words.atOnce(title), takes(set)]
    : [
        words.goesInto(into, own),
        ...(waits ? [words.afterYes(title), words.invited] : [words.atOnce(title)]),
      ];
  return (
    <>
      <h2>{set.open ? words.now : words.once}</h2>
      <Values
        label={set.open ? words.now : words.once}
        of={ready([
          { label: words.who, value: `${whoIn(domains)} ${words.ended}` },
          { label: words.what, value: gets.join(" ") },
          { label: words.flood, value: words.floods(title) },
        ])}
      />
    </>
  );
};

/** One organization for all or one for each, which takes a word on the app. */
const Where = ({ saving, set }: { saving: Saving<Fields>; set: SignUp }) => {
  const { value: each, onChange } = saving.field("own");
  const word = saving.field("keeps_apart");
  const { help } = words;
  const one = set.open && set.own ? `${help.one} ${help.oneAgain}` : help.one;
  return (
    <>
      <Choice
        name="own"
        legend={words.where}
        options={[
          { id: "one", label: words.one },
          { id: "each", label: words.labels.own },
        ]}
        value={each ? "each" : "one"}
        onChange={(to) => {
          onChange(to === "each");
          // It was said of what is not chosen any more.
          word.onChange(false);
        }}
        note={each ? help.own : one}
      />
      {each && !(set.open && set.own) && (
        <>
          {/* What stands above is still as it is now. */}
          {set.open && <p role="status">{takes(set)}</p>}
          <Tick {...word} label={words.labels.keeps_apart} note={help.keeps_apart} />
        </>
      )}
    </>
  );
};

const More = ({
  saving,
  set,
  open,
}: {
  saving: Saving<Fields>;
  set: SignUp;
  open: boolean | undefined;
}) => {
  const each = saving.values.own;
  return (
    <Advanced count={each ? 1 : 2} unusual={unusualIn(set, each)} open={open}>
      <AddressList
        {...saving.field("domains")}
        label={words.labels.domains}
        help={words.help.domains}
      />
      {/* Nobody else is there to say it where each makes an organization of their own. */}
      {!each && (
        <Tick {...saving.field("waits")} label={words.labels.waits} note={words.help.waits} />
      )}
    </Advanced>
  );
};
