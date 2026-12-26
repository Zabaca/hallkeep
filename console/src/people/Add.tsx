import { useState } from "react";
import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { readAgain, useList, useRead } from "../api/read.ts";
import { thingId } from "../app/areas.ts";
import { Lines } from "../app/Lines.tsx";
import { Thing } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { Advanced } from "../kit/Advanced.tsx";
import { ActionButton, Button } from "../kit/Button.tsx";
import { Checks, Field } from "../kit/Form.tsx";
import { ProblemView } from "../kit/ProblemView.tsx";
import { SecretOnce } from "../kit/SecretOnce.tsx";
import { unlessHeld } from "../lib/holding.ts";
import { ready } from "../lib/load.ts";
import { type Problem, ProblemError, toProblem } from "../lib/problem.ts";
import { forgetOnce, onceFor } from "../save/kept.ts";
import { SavingForm } from "../save/SavingForm.tsx";
import { useAdding } from "../save/use-saving.ts";
import { words } from "./Add.words.ts";
import { addressesIn, MOST_AT_ONCE, type Typed } from "./addresses.ts";
import { Choose } from "./Choose.tsx";
import "./people.css";
import { ROLES, type Role } from "./roles.ts";
import { words as shared } from "./shared.words.ts";

type Made = Answer<"post", "/invitations">;

/** What came of one address. Without `made` and without `problem` it was not tried. */
interface Outcome {
  address: string;
  made?: Made | undefined;
  problem?: Problem | undefined;
}

type Values = {
  addresses: string;
  name: string;
  role: string;
  byHand: boolean;
  groups: readonly string[];
};

/** After one of these, the addresses that are left would meet the same. */
const STOPS =
  /^(unreachable|no_mail_server|too_many_invitations|not_permitted|role_above_own|not_signed_in|sign_in_missing|database_unavailable|database_busy)$/;

/** The API calls the field `address`; the form has one for many. */
const atAddresses = (problem: Problem): Problem => ({
  ...problem,
  field: problem.field === "address" ? "addresses" : problem.field,
  faults: problem.faults?.map((fault) =>
    fault.field === "address" ? { ...fault, field: "addresses" } : fault,
  ),
});

const wrong = (code: string, title: string, fix?: string) =>
  new ProblemError({ code, title, detail: "", fix, field: "addresses" });

export default function Add({ id }: { id: string }) {
  return id === "" ? <AddForm address="" draft="new-person" /> : <Again id={id} />;
}

/** For someone who left: the form with their address in it. */
const Again = ({ id }: { id: string }) => {
  const person = useRead("/people/{person}", { person: id });
  if (person.load.state !== "ready") {
    return (
      <Thing of={person.load} kind={words.kind} title={() => words.title}>
        {() => null}
      </Thing>
    );
  }
  return <AddForm address={person.load.value.address} draft={`new-person.${id}`} />;
};

const AddForm = ({ address, draft }: { address: string; draft: string }) => {
  const api = useApi();
  const organization = useOrganization();
  const [done, setDone] = useState<Outcome[]>();
  const { close } = useOpen();

  const invite = async (values: Values, typed: Typed[]): Promise<Outcome[]> => {
    const outcomes: Outcome[] = [];
    let stopped = false;
    for (const one of typed) {
      if (stopped) {
        outcomes.push({ address: one.address });
        continue;
      }
      const name = one.name ?? (typed.length === 1 ? values.name.trim() : "");
      const body = {
        address: one.address,
        ...(name === "" ? {} : { name }),
        ...(values.role === "member" ? {} : { role: values.role as Role }),
        ...(values.groups.length === 0 ? {} : { groups: [...values.groups] }),
        ...(values.byHand ? { send: false } : {}),
      };
      // One `once` for each address, so that trying again invites nobody twice.
      const what = `${draft}:${one.address.toLowerCase()}`;
      const once = onceFor(organization, what, JSON.stringify(body));
      try {
        const { value } = await api.post("/invitations", {}, body, { once });
        forgetOnce(organization, what);
        outcomes.push({ address: one.address, made: value });
      } catch (thrown) {
        const problem = toProblem(thrown);
        if (/^(made_and_removed|idempotency_key_reused)$/.test(problem.code)) {
          forgetOnce(organization, what);
        }
        outcomes.push({ address: one.address, problem });
        stopped = STOPS.test(problem.code);
      }
    }
    return outcomes;
  };

  const adding = useAdding<Values, Outcome[]>({
    name: draft,
    empty: { addresses: address, name: "", role: "member", byHand: false, groups: [] },
    send: async (values) => {
      const typed = addressesIn(values.addresses);
      if (typed.length === 0) throw wrong("address_missing", words.nothingTyped);
      if (typed.length > MOST_AT_ONCE) {
        throw wrong("too_many_addresses", words.tooMany(MOST_AT_ONCE), words.tooManyFix);
      }
      const outcomes = await invite(values, typed);
      const [first] = outcomes;
      // One address that did not go through is said at its field, with all that was typed.
      if (typed.length === 1 && first?.problem !== undefined) {
        throw new ProblemError(atAddresses(first.problem));
      }
      return { value: outcomes };
    },
    onMade: setDone,
  });

  const mail = useRead("/mail", {});
  const groups = useList("/groups", {});
  const noMail = mail.load.state === "ready" && mail.load.value.through === "nothing";
  const addresses = adding.field("addresses");
  const name = adding.field("name");
  const role = adding.field("role");
  const byHand = adding.field("byHand");
  const chosen = adding.field("groups");
  const count = addressesIn(addresses.value).length;
  const links = noMail || byHand.value;
  const unusual = [name.value !== "", role.value !== "member", !noMail && byHand.value].filter(
    Boolean,
  ).length;
  const mine = ROLES.indexOf(organization.role);

  return (
    <Thing of={ready(null)} kind={words.kind} title={() => words.title} under={() => words.detail}>
      {() =>
        done !== undefined ? (
          <Results
            outcomes={done}
            change={setDone}
            again={(failed) => {
              addresses.onChange(failed.join("\n"));
              setDone(undefined);
            }}
            more={() => setDone(undefined)}
          />
        ) : (
          <>
            {noMail && (
              <div className="stack-tight">
                <p>{words.noMail}</p>
                {organization.may("change_organization") && (
                  <>
                    <p className="soft">{words.noMailHow}</p>
                    <pre className="code">{words.noMailCommand}</pre>
                  </>
                )}
              </div>
            )}
            <SavingForm
              saving={adding}
              cancel={() => {
                adding.undo();
                close();
              }}
              label={words.form}
              submit={links ? words.make(count) : words.send(count)}
              busy={words.busy}
              labels={{
                addresses: words.addresses,
                name: words.name,
                role: words.role,
                byHand: words.byHand,
                groups: words.groups,
              }}
            >
              <Field {...addresses} label={words.addresses} help={words.addressesHelp} multiline />
              {groups.load.state === "failed" && <ProblemView problem={groups.load.problem} />}
              {groups.load.state === "ready" && groups.load.value.length > 0 && (
                <Checks
                  {...chosen}
                  value={chosen.value}
                  onChange={(value) => chosen.onChange(value)}
                  legend={words.groups}
                  help={words.groupsHelp}
                  options={groups.load.value.map((group) => ({ id: group.id, label: group.title }))}
                />
              )}
              <Advanced count={noMail ? 2 : 3} unusual={unusual}>
                <Field {...name} label={words.name} help={words.nameHelp} />
                <Choose
                  label={words.role}
                  help={words.roleHelp}
                  value={role.value}
                  onChange={role.onChange}
                  options={ROLES.slice(0, mine + 1).map((id) => ({
                    id,
                    label: shared.roles[id],
                  }))}
                />
                {!noMail && (
                  <label className="check">
                    <input
                      type="checkbox"
                      checked={byHand.value}
                      onChange={(event) => byHand.onChange(event.target.checked)}
                    />
                    <b>{words.byHand}</b>
                    <span className="soft">{words.byHandNote}</span>
                  </label>
                )}
              </Advanced>
            </SavingForm>
          </>
        )
      }
    </Thing>
  );
};

/** What came of each address, and what can be handed on. */
const Results = ({
  outcomes,
  change,
  again,
  more,
}: {
  outcomes: Outcome[];
  change: (outcomes: Outcome[]) => void;
  again: (failed: string[]) => void;
  more: () => void;
}) => {
  const api = useApi();
  const { close } = useOpen();
  const [kept, setKept] = useState<string>();
  const text = words.done;

  const made = outcomes.filter((one) => one.made !== undefined);
  const byLetter = made.filter((one) => one.made?.letter != null);
  const byLink = made.filter((one) => typeof one.made?.link === "string");
  const shownBefore = made.filter((one) => one.made?.letter == null && one.made?.link == null);
  const failed = outcomes.filter((one) => one.made === undefined);
  const value =
    byLink.length === 1
      ? (byLink[0]?.made?.link ?? "")
      : byLink.map((one) => `${one.address}\n${one.made?.link}`).join("\n\n");
  const unsaved = byLink.length > 0 && kept !== value;

  /** A new link in place of the one there is, to be passed on. */
  const byHandFor = async (one: Outcome) => {
    const params = { invitation: one.made?.id ?? "" };
    const answer = await api.post("/invitations/{invitation}/send-again", params, { send: false });
    change(outcomes.map((it) => (it === one ? { ...it, made: answer.value } : it)));
    readAgain();
  };

  return (
    <div className="stack">
      <div role="status">
        <h2>
          {failed.length === 0
            ? text.all(made.map((one) => one.made?.name ?? one.address))
            : made.length === 0
              ? text.none
              : text.some(made.length, outcomes.length)}
        </h2>
      </div>

      {byLink.length > 0 && (
        <div className="stack-tight">
          <p>{text.passOn(byLink.length)}</p>
          {byLink.length === 1 && <p className="soft">{byLink[0]?.address}</p>}
          {unsaved ? (
            <SecretOnce
              label={byLink.length === 1 ? text.link : text.links}
              value={value}
              onKept={() => setKept(value)}
            />
          ) : (
            <p>{text.saved(byLink.length)}</p>
          )}
        </div>
      )}

      {byLetter.length > 0 && (
        <Lines label={words.form}>
          {byLetter.map((one) => (
            <li key={one.address} className="outcome">
              <p>{text.letter(one.address)}</p>
              <ActionButton
                label={text.instead}
                busyLabel={text.making}
                action={() => byHandFor(one)}
              />
            </li>
          ))}
        </Lines>
      )}
      {byLetter.length > 0 && (
        <p className="soft">
          {text.letterHelp} {text.insteadHelp}
        </p>
      )}

      {shownBefore.map((one) => (
        <div key={one.address} className="stack-tight">
          <p>{text.lost(one.address)}</p>
          <ActionButton
            label={text.another}
            busyLabel={text.making}
            action={() => byHandFor(one)}
          />
        </div>
      ))}

      {made.map((one) =>
        one.made?.notes
          .filter((note) => note.code === "begins_again")
          .map((note) => (
            <p key={`${one.address}${note.code}`}>
              {note.detail} {note.fix}
            </p>
          )),
      )}

      {failed.map((one) => (
        <div key={one.address} className="stack-tight">
          {one.problem === undefined ? (
            <p>{text.notTried(one.address)}</p>
          ) : (
            <>
              <p>
                <b>{one.address}</b>
              </p>
              <ProblemView problem={one.problem} />
              <Toward address={one.address} problem={one.problem} />
            </>
          )}
        </div>
      ))}

      <div className="buttons">
        {failed.length > 0 && (
          <Button tone="main" onClick={() => unlessHeld(() => again(failed.map((f) => f.address)))}>
            {text.again}
          </Button>
        )}
        <Button onClick={() => unlessHeld(more)}>{text.more}</Button>
        <Button onClick={close}>{text.close}</Button>
      </div>
    </div>
  );
};

/** Where to go about an address that is taken. */
const Toward = ({ address, problem }: { address: string; problem: Problem }) => {
  const api = useApi();
  const { show } = useOpen();
  if (problem.code !== "already_member" && problem.code !== "already_invited") return null;
  const member = problem.code === "already_member";
  return (
    <ActionButton
      label={member ? words.done.openPerson : words.done.open}
      busyLabel={words.done.looking}
      action={async () => {
        const found = member
          ? (await api.get("/people", {}, { address })).value.items[0]
          : (await api.get("/invitations", {}, { address, state: "open" })).value.items[0];
        if (found === undefined) {
          throw new ProblemError({ code: "not_found", title: words.done.notFound, detail: "" });
        }
        show(thingId(member ? "person" : "invitation", found.id));
      }}
    />
  );
};
