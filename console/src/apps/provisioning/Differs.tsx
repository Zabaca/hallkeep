import { useApi, useOrganization } from "../../api/organization.ts";
import { type Read, readAgain } from "../../api/read.ts";
import { Advanced } from "../../kit/Advanced.tsx";
import { Confirm } from "../../kit/Confirm.tsx";
import { moment } from "../../people/moment.ts";
import { nested } from "../../save/draft.ts";
import { NotShown, SavingForm } from "../../save/SavingForm.tsx";
import { useSaving } from "../../save/use-saving.ts";
import { Choice, type Option } from "../Choice.tsx";
import { heldTo } from "../held-to.ts";
import { Tick } from "../Tick.tsx";
import { words as closing } from "./Accounts.words.ts";
import { words } from "./Differs.words.ts";
import {
  areFew,
  differing,
  type Preview,
  type Provisioning,
  settingsOf,
  takesYesesBack,
  unusualIn,
} from "./looked.ts";
import { Counted } from "./Preview.tsx";

/** What the look of each night found, which is no question: nobody asked for it, and by day it can be another. */
export const Night = ({ is, last }: { is: Provisioning; last: Preview }) => {
  const say = words.night;
  const kinds = differing(last.counts);
  const many = kinds.reduce((all, kind) => all + last.counts[kind], 0);
  const at = moment(last.made_at);
  const { title } = is.app;
  return (
    <>
      <h3>{say.title}</h3>
      <p>{many === 0 ? say.fits(at, last.counts.asks > 0) : say.differs(at, many)}</p>
      {last.unread > 0 && <p>{closing.unread(title, last.unread)}</p>}
      {last.left_out > 0 && <p>{closing.leftOut(title, last.left_out)}</p>}
      {many > 0 && (
        <>
          <div className="looked">
            {kinds.map((kind) => (
              <Counted
                key={`${last.id} ${kind}`}
                is={is}
                last={last}
                kind={kind}
                few={areFew(last.counts)}
              />
            ))}
          </div>
          <p>{is.connection?.puts_right ? say.putRight : say.onlyShown}</p>
        </>
      )}
    </>
  );
};

/** What the draft of the settings is kept under. */
export const waysDraft = (app: string) => `provisioning-ways.${app}`;

/** What is there already elsewhere on the page, or, of groups, does nothing yet. */
const ELSEWHERE = ["address", "ways.groups"];

/** What few need: the address and the token anew, what is done in the app and how, and the end of it. */
export const More = ({
  is,
  read,
  open,
  connecting,
}: {
  is: Provisioning;
  read: Read<Provisioning>;
  /** Whether something in it was filled in and not saved. */
  open: boolean;
  /** The form for the address and the token, where it does not stand open already. */
  connecting: React.ReactNode;
}) => {
  if (is.connection === null) return null;
  const settings = settingsOf(is);
  return (
    <Advanced
      count={Object.keys(settings).length + (connecting ? 2 : 0)}
      unusual={unusualIn(settings)}
      open={open}
    >
      {connecting}
      <Doing is={is} read={read} />
      <NotShown of={is.connection} known={[...ELSEWHERE, ...Object.keys(settings)]} />
      <Stop is={is} read={read} />
    </Advanced>
  );
};

const options = <T extends string>(labels: Record<T, string>): Option<T>[] =>
  (Object.keys(labels) as T[]).map((id) => ({ id, label: labels[id] }));

const Doing = ({ is, read }: { is: Provisioning; read: Read<Provisioning> }) => {
  const api = useApi();
  const own = useOrganization().title;
  const { title } = is.app;
  const saving = useSaving({
    name: waysDraft(is.app.id),
    read,
    value: is,
    fields: settingsOf,
    send: async (changes, version) => {
      const params = { app: is.app.id };
      const got = await api.patch("/apps/{app}/provisioning", params, nested(changes), { version });
      // What was read of the accounts is gone with most of these.
      readAgain();
      return got;
    },
  });
  const { field, values } = saving;
  const tick = (
    name:
      | "ways.keeps_user_name"
      | "ways.finds_by_external_id"
      | "ways.closed_holds_address"
      | "ways.plain_json",
    note: string,
  ) => <Tick {...field(name)} label={words.labels[name]} note={note} under />;
  return (
    <SavingForm
      saving={saving}
      label={words.form(title)}
      submit={words.submit}
      busy={words.busy}
      labels={words.labels}
    >
      <Choice
        {...field("closing")}
        legend={words.labels.closing}
        options={options(words.closing)}
        note={values.closing === "delete" ? words.deletes(is.deletions_in_a_day, own) : undefined}
      />
      <Tick {...field("puts_right")} label={words.labels.puts_right} note={words.putsRight} under />
      <h3>{words.how(title)}</h3>
      <p className="help">{words.howHelp(title)}</p>
      <Choice
        {...field("ways.external_ids")}
        legend={words.labels["ways.external_ids"]}
        options={options(words.external_ids)}
      />
      {tick("ways.finds_by_external_id", words.finds_by_external_id)}
      <Choice
        {...field("ways.finds_by_address")}
        legend={words.labels["ways.finds_by_address"]}
        options={options(words.finds_by_address)}
      />
      <Choice
        {...field("ways.changes")}
        legend={words.labels["ways.changes"]}
        options={options(words.changes)}
      />
      {tick("ways.keeps_user_name", words.keeps_user_name)}
      {tick("ways.closed_holds_address", words.closed_holds_address)}
      {tick("ways.plain_json", words.plain_json)}
      {takesYesesBack(settingsOf(is), values) && <p role="status">{words.takesBack}</p>}
    </SavingForm>
  );
};

/** Ending it closes nobody's account, which is what whoever presses it has to know. */
const Stop = ({ is, read }: { is: Provisioning; read: Read<Provisioning> }) => {
  const api = useApi();
  const say = words.stop;
  const { id, title } = is.app;
  return (
    <div className="buttons">
      <Confirm
        trigger={say.trigger}
        title={say.title(title)}
        lost={[...(is.known > 0 ? [say.stay(title, is.known)] : []), say.known, say.token(title)]}
        note={say.note(title)}
        yes={{
          label: say.yes,
          busyLabel: say.busy,
          action: () =>
            heldTo(read, async (version) => {
              const path = "/apps/{app}/provisioning";
              read.put(await api.remove(path, { app: id }, { version }));
              readAgain();
            }),
        }}
        no={say.no}
      />
    </div>
  );
};
