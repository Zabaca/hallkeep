import { useEffect, useRef, useState } from "react";
import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { readAgain, useList, useRead } from "../api/read.ts";
import { thingId } from "../app/areas.ts";
import { Line, Lines } from "../app/Lines.tsx";
import { Thing } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { Advanced } from "../kit/Advanced.tsx";
import { ActionButton, Button } from "../kit/Button.tsx";
import { Checks, Field } from "../kit/Form.tsx";
import { ProblemView } from "../kit/ProblemView.tsx";
import { SecretOnce } from "../kit/SecretOnce.tsx";
import { moveFocus } from "../lib/focus.ts";
import { unlessHeld } from "../lib/holding.ts";
import { ready } from "../lib/load.ts";
import { type Problem, ProblemError, toProblem } from "../lib/problem.ts";
import { forgetOnce, keptDraft, onceFor } from "../save/kept.ts";
import { SavingForm } from "../save/SavingForm.tsx";
import { useForMaker } from "../save/unseen.ts";
import { useAdding } from "../save/use-saving.ts";
import { words } from "./Add.words.ts";
import { addressesIn, asTyped, type Typed } from "./addresses.ts";
import { Choose } from "./Choose.tsx";
import "./people.css";
import { ROLES, type Role } from "./roles.ts";
import { words as shared } from "./shared.words.ts";
import { useOpens } from "./use-opens.ts";

type Made = Answer<"post", "/invitations">;

/** What came of one address. Without `made` and without `problem` it was not tried. */
interface Outcome extends Typed {
  made?: (Made & { unseen?: true }) | undefined;
  problem?: Problem | undefined;
}

type Values = {
  addresses: string;
  name: string;
  role: string;
  byHand: boolean;
  groups: readonly string[];
};

/** Up to this many letters each have a line and a button of their own. */
const EACH = 3;
/** After this many "too many letters" in a row, no more of these go today. */
const IN_A_ROW = 3;

/** After one of these, the addresses that are left would meet the same. */
const STOPS =
  /^(unreachable|no_mail_server|too_many_invitations|not_permitted|role_above_own|not_signed_in|sign_in_missing|sign_in_again|database_unavailable|database_busy|somebody_else|not_sent)$/;

/** After one of these they sign in and come back, so what did not go through is kept for then. */
const SIGN_IN = /^(sign_in_again|not_signed_in|sign_in_missing|somebody_else)$/;

const forSignIn = (outcomes: Outcome[]): Problem | undefined =>
  outcomes.find((one) => SIGN_IN.test(one.problem?.code ?? ""))?.problem;

/** A wrong address is said as such, and not as a request that cannot be taken. */
const said = (problem: Problem, address: string): Problem => {
  const fault = problem.faults?.find((one) => one.field === "address");
  if (fault?.code !== "value_wrong") return problem;
  const { reference } = problem;
  return {
    code: fault.code,
    title: words.notAddress(address),
    detail: "",
    fix: fault.fix,
    field: "address",
    reference,
  };
};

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
  const forMaker = useForMaker();
  const [done, setDone] = useState<Outcome[]>();
  const { close } = useOpen();
  /** How far a long list is, while it is sent. */
  const [sending, setSending] = useState<{ done: number; of: number }>();
  const stopped = useRef(false);
  /** What was filled in, to stand there again for what did not go through. */
  const sent = useRef<Values>(undefined);
  const form = useRef<HTMLDivElement>(null);
  const returned = useRef(false);

  useEffect(() => {
    if (done !== undefined || !returned.current) return;
    returned.current = false;
    moveFocus(form.current?.querySelector("textarea"));
  }, [done]);

  useEffect(() => {
    if (sending === undefined) return;
    const warn = (event: BeforeUnloadEvent) => event.preventDefault();
    window.addEventListener("beforeunload", warn);
    return () => window.removeEventListener("beforeunload", warn);
  }, [sending]);

  const invite = async (values: Values, typed: Typed[]): Promise<Outcome[]> => {
    const outcomes: Outcome[] = [];
    stopped.current = false;
    let refused = 0;
    for (const one of typed) {
      if (stopped.current) {
        outcomes.push(one);
        continue;
      }
      if (typed.length > 1) setSending({ done: outcomes.length, of: typed.length });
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
        outcomes.push({ ...one, made: value });
        refused = 0;
      } catch (thrown) {
        const problem = toProblem(thrown);
        if (/^(made_and_removed|idempotency_key_reused)$/.test(problem.code)) {
          forgetOnce(organization, what);
        }
        outcomes.push({ ...one, problem: said(problem, one.address) });
        refused = problem.code === "too_many_letters" ? refused + 1 : 0;
        if (STOPS.test(problem.code) || refused === IN_A_ROW) stopped.current = true;
      }
    }
    setSending(undefined);
    return outcomes;
  };

  const taken = (one: Outcome): Outcome =>
    one.made === undefined
      ? one
      : { ...one, made: forMaker(one.made, "link", { invitation: one.made.id }) };

  const adding = useAdding<Values, Outcome[]>({
    name: draft,
    empty: { addresses: address, name: "", role: "member", byHand: false, groups: [] },
    send: async (values) => {
      const typed = addressesIn(values.addresses);
      if (typed.length === 0) throw wrong("address_missing", words.nothingTyped);
      sent.current = values;
      const outcomes = await invite(values, typed);
      const [first] = outcomes;
      // One address that did not go through is said at its field, with all that was typed.
      if (typed.length === 1 && first?.problem !== undefined) {
        throw new ProblemError(atAddresses(first.problem));
      }
      // None went through, so all of it stays in the form, with the way to sign in.
      const again = forSignIn(outcomes);
      if (again !== undefined && outcomes.every((one) => one.made === undefined)) {
        const { field: _, faults: __, ...problem } = again;
        throw new ProblemError(problem);
      }
      // All at the end: none of them was on the screen before it.
      return { value: outcomes.map((one) => taken(one)) };
    },
    onMade: setDone,
  });

  const mail = useRead("/mail", {});
  const groups = useList("/groups", {});
  const opens = useOpens();
  const noMail = mail.load.state === "ready" && mail.load.value.through === "nothing";
  const addresses = adding.field("addresses");
  const name = adding.field("name");
  const role = adding.field("role");
  const byHand = adding.field("byHand");
  const chosen = adding.field("groups");

  /** With the groups and the role that were chosen for them. */
  const putBack = (failed: Outcome[]) => {
    const was = sent.current;
    addresses.onChange(failed.map(asTyped).join("\n"));
    if (was === undefined) return;
    role.onChange(was.role);
    byHand.onChange(was.byHand);
    chosen.onChange(was.groups);
  };
  // Part of a long list went through and the sign-in ran out: the rest waits for them.
  const rest = useRef(putBack);
  rest.current = putBack;
  useEffect(() => {
    if (done === undefined || forSignIn(done) === undefined) return;
    rest.current(done.filter((one) => one.made === undefined));
  }, [done]);
  // Folded away, what was filled in there would seem to be gone after signing in.
  const [open] = useState(() =>
    ["name", "role", "byHand"].some((field) => field in keptDraft(organization, draft)),
  );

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
              putBack(failed);
              returned.current = true;
              setDone(undefined);
            }}
            more={() => {
              returned.current = true;
              setDone(undefined);
            }}
          />
        ) : (
          <div ref={form} className="stack">
            {/* The groups and whether mail goes out both change what stands above the button. */}
            {(mail.load.state === "loading" || groups.load.state === "loading" || opens.coming) && (
              <span data-coming hidden />
            )}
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
                // While a list is sent, this stops it, and what came of it is shown.
                if (sending !== undefined) {
                  stopped.current = true;
                  return;
                }
                adding.undo();
                close();
              }}
              label={words.form}
              submit={links ? words.make(count) : words.send(count)}
              busy={sending === undefined ? words.busy : words.sending(sending.done, sending.of)}
              labels={{
                addresses: words.addresses,
                name: words.name,
                role: words.role,
                byHand: words.byHand,
                groups: words.groups,
              }}
            >
              <p role="status" className="visually-hidden">
                {sending === undefined
                  ? ""
                  : words.sent(sending.done - (sending.done % 10), sending.of)}
              </p>
              <Field {...addresses} label={words.addresses} help={words.addressesHelp} multiline />
              {groups.load.state === "failed" && <ProblemView problem={groups.load.problem} />}
              {opens.problem !== undefined && <ProblemView problem={opens.problem} />}
              {/* Without it, "Send" would promise a letter that there may be nothing to send. */}
              {mail.load.state === "failed" && <ProblemView problem={mail.load.problem} />}
              {groups.load.state === "ready" && groups.load.value.length > 0 && (
                <Checks
                  {...chosen}
                  value={chosen.value}
                  onChange={(value) => chosen.onChange(value)}
                  legend={words.groups}
                  help={words.groupsHelp}
                  under
                  options={groups.load.value.map((group) => ({
                    id: group.id,
                    label: group.title,
                    note: opens.apps && words.opens(opens.apps.get(group.id) ?? []),
                  }))}
                />
              )}
              <Advanced count={noMail ? 2 : 3} unusual={unusual} open={open}>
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
          </div>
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
  again: (failed: Outcome[]) => void;
  more: () => void;
}) => {
  const api = useApi();
  const forMaker = useForMaker();
  const { show, close } = useOpen();
  const [kept, setKept] = useState<string>();
  const text = words.done;

  const made = outcomes.filter((one) => one.made !== undefined);
  const byLetter = made.filter((one) => one.made?.letter != null);
  const byLink = made.filter((one) => typeof one.made?.link === "string");
  const shownBefore = made.filter((one) => one.made?.letter == null && one.made?.link == null);
  const failed = outcomes.filter((one) => one.made === undefined);
  const refused = failed.filter((one) => one.problem !== undefined);
  const signIn = forSignIn(outcomes);
  const untried = failed.filter((one) => one.problem === undefined);
  const value =
    byLink.length === 1
      ? (byLink[0]?.made?.link ?? "")
      : byLink.map((one) => `${one.address}\n${one.made?.link}`).join("\n\n");
  const unsaved = byLink.length > 0 && kept !== value;

  // The button that was pressed is gone, so the focus goes to what came of it.
  const heading = useRef<HTMLHeadingElement>(null);
  const links = useRef<HTMLDivElement>(null);
  const savedLine = useRef<HTMLParagraphElement>(null);
  const shown = useRef(value);
  useEffect(() => moveFocus(heading.current), []);
  useEffect(() => {
    if (shown.current === value) return;
    shown.current = value;
    moveFocus(links.current);
  }, [value]);
  useEffect(() => {
    if (kept !== undefined) moveFocus(savedLine.current);
  }, [kept]);

  /** A new link in place of the one there is, to be passed on. */
  const byHandFor = async (one: Outcome) => {
    const params = { invitation: one.made?.id ?? "" };
    const answer = await api.post("/invitations/{invitation}/send-again", params, { send: false });
    const made = forMaker(answer.value, "link", { invitation: answer.value.id });
    change(outcomes.map((it) => (it === one ? { ...it, made } : it)));
    readAgain();
  };

  /** Where to go about an address that is taken. */
  const toward = (one: Outcome) => {
    const code = one.problem?.code;
    if (code !== "already_member" && code !== "already_invited") return undefined;
    const member = code === "already_member";
    const label = member ? text.openPerson : text.open;
    const { address } = one;
    return {
      label,
      said: text.openSaid(label, address),
      busyLabel: text.looking,
      action: async () => {
        const found = member
          ? (await api.get("/people", {}, { address })).value.items[0]
          : (await api.get("/invitations", {}, { address, state: "open" })).value.items[0];
        if (found === undefined) {
          throw new ProblemError({ code: "not_found", title: text.notFound, detail: "" });
        }
        show(thingId(member ? "person" : "invitation", found.id));
      },
    };
  };

  return (
    <div className="stack">
      <h2 ref={heading} tabIndex={-1}>
        {failed.length === 0
          ? text.all(made.map((one) => one.made?.name ?? one.address))
          : made.length === 0
            ? text.none
            : text.some(made.length, outcomes.length)}
      </h2>

      {/* What was said of the one request, that nothing was changed, is not so of the list. */}
      {signIn !== undefined && <ProblemView problem={{ ...signIn, detail: "" }} />}

      {byLink.length > 0 && (
        <div ref={links} tabIndex={-1} className="stack-tight">
          <p>{text.passOn(byLink.length)}</p>
          {byLink.length === 1 && <p className="soft">{byLink[0]?.address}</p>}
          {unsaved ? (
            <SecretOnce
              label={byLink.length === 1 ? text.link : text.links}
              value={value}
              onKept={() => setKept(value)}
            />
          ) : (
            <p ref={savedLine} tabIndex={-1}>
              {text.saved(byLink.length)}
            </p>
          )}
        </div>
      )}

      {byLetter.length > 0 && (
        <div className="stack-tight">
          {byLetter.length <= EACH ? (
            <Lines label={words.form}>
              {byLetter.map((one) => (
                <li key={one.address} className="outcome">
                  <p>{text.letter(one.address)}</p>
                  <ActionButton
                    label={text.instead}
                    busyLabel={text.making}
                    action={() => byHandFor(one)}
                  >
                    <span className="soft">{text.insteadHelp}</span>
                  </ActionButton>
                </li>
              ))}
            </Lines>
          ) : (
            <>
              <p>{text.letters(byLetter.length)}</p>
              <details className="more">
                <summary>{text.whom}</summary>
                <p className="soft">{text.insteadHelp}</p>
                <Lines label={words.form}>
                  {byLetter.map((one) => (
                    <Line
                      key={one.address}
                      act={{
                        label: text.linkInstead,
                        said: text.linkInsteadSaid(one.address),
                        busyLabel: text.making,
                        action: () => byHandFor(one),
                      }}
                    >
                      {one.address}
                    </Line>
                  ))}
                </Lines>
              </details>
            </>
          )}
          <p className="soft">{text.letterHelp}</p>
        </div>
      )}

      {shownBefore.map((one) => (
        <div key={one.address} className="stack-tight">
          <p>{one.made?.unseen ? text.unseen(one.address) : text.lost(one.address)}</p>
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

      {refused.length > 0 && (
        <Lines label={text.refused}>
          {refused.map((one) => (
            <Line key={one.address} act={toward(one)}>
              <b>{one.address}</b>{" "}
              <span className="soft">
                {one.problem?.field === "address" && one.problem.code === "value_wrong"
                  ? text.isNot
                  : one.problem?.title}
              </span>
            </Line>
          ))}
        </Lines>
      )}
      {untried.length > 0 && (
        <details className="more">
          <summary>{text.notTried(untried.length)}</summary>
          <p>{untried.map((one) => one.address).join(", ")}</p>
        </details>
      )}

      <div className="buttons">
        {failed.length > 0 && (
          <Button tone="main" onClick={() => unlessHeld(() => again(failed))}>
            {text.again}
          </Button>
        )}
        <Button onClick={() => unlessHeld(more)}>{text.more}</Button>
        <Button onClick={close}>{text.close}</Button>
      </div>
    </div>
  );
};
