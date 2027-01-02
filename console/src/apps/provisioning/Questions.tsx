import { type ReactNode, useEffect, useRef, useState } from "react";
import { useApi, useOrganization } from "../../api/organization.ts";
import { readAgain, useInLists, useList, useRead } from "../../api/read.ts";
import { Handle } from "../../app/Page.tsx";
import { useOpen } from "../../frame/use-open.ts";
import { ActionButton, Button } from "../../kit/Button.tsx";
import { Confirm } from "../../kit/Confirm.tsx";
import { Checks } from "../../kit/Form.tsx";
import { Loaded } from "../../kit/Loaded.tsx";
import { moveFocus } from "../../lib/focus.ts";
import { ProblemError } from "../../lib/problem.ts";
import { usePressedAnew } from "../../lib/use-pressed-anew.ts";
import { moment } from "../../people/moment.ts";
import { Changed } from "./Changed.tsx";
import { isUndone, type Provisioning, WAITING_PAGE, type Waiting } from "./looked.ts";
import { words } from "./Questions.words.ts";
import {
  addressesIn,
  alikeTo,
  askedOf,
  byName,
  hasTheirAddress,
  isAboveTheirRole,
  isNotTold,
  placeOf,
  questionOf,
  rowOf,
  strangeIn,
  yesOf,
  yesToAll,
} from "./questions.ts";

/**
 * Whose accounts wait for somebody's word, one question at a time, the oldest first. What the app has refused is no
 * question. It is said above (Standing), where the list is read again too, now and then.
 */
export const Questions = ({ is, ask }: { is: Provisioning; ask: () => Promise<unknown> }) => {
  const api = useApi();
  const inLists = useInLists();
  const params = { app: is.app.id };
  const path = "/apps/{app}/provisioning/waiting";
  const list = useList(path, params, {}, WAITING_PAGE);
  const read = list.load.state === "ready" ? list.load.value : [];
  const counted = read.filter((one) => !isNotTold(one));
  const all = counted.filter((one) => !isUndone(one));
  const undone = counted.length - all.length;
  /**
   * The question that stands here stays until something is pressed. Whoever comes back from looking in the app presses
   * at once, and by then the list may have been read again: the yes would be to another account.
   */
  const [held, setHeld] = useState<Waiting>();
  const [said, setSaid] = useState<string>();
  const first = all[0];
  useEffect(() => {
    if (held === undefined && first !== undefined) setHeld(first);
  }, [held, first]);
  // More of them come after a yes, and go once somebody else has said one.
  const many = useRef(is.waiting);
  useEffect(() => {
    if (many.current !== is.waiting) readAgain();
    many.current = is.waiting;
  }, [is.waiting]);

  const box = useRef<HTMLHeadingElement>(null);
  const pressed = useRef(false);
  /** Whether the one that stands here came by a press, in the place of another. */
  const [isInPlace, setInPlace] = useState(false);
  // The same question as it was read last: only after somebody was looked at does the API say what a yes would mean.
  const one = (held && all[placeOf(held, all)]) ?? held ?? first;
  const shown = one && `${one.person.id} ${one.read}`;
  // biome-ignore lint/correctness/useExhaustiveDependencies: another question is what it is about
  useEffect(() => {
    if (pressed.current) moveFocus(box.current);
    pressed.current = false;
  }, [shown]);
  const goTo = (next: Waiting | undefined) => {
    pressed.current = true;
    setInPlace(true);
    setHeld(next);
  };

  /** About all of these or none, each as it was read, and then the next one. */
  const answer = async (to: readonly Waiting[], send: () => Promise<unknown>, says: string) => {
    try {
      await send();
    } catch (thrown) {
      if (!(thrown instanceof ProblemError)) throw thrown;
      // What is asked now is read, and what stands here says that it is over if it is.
      if (/^(question_outdated|account_stays)$/.test(thrown.problem.code)) readAgain();
      throw new ProblemError(byName(thrown.problem, to));
    }
    setSaid(says);
    const at = one === undefined ? 0 : placeOf(one, all);
    const left = [...all.slice(at), ...all.slice(0, Math.max(at, 0))];
    goTo(left.find((other) => placeOf(other, to) < 0));
    // Gone at once, or one that was just answered could be the next to be asked.
    inLists(path, (items) => items.filter((other) => placeOf(other, to) < 0), params);
    readAgain();
  };
  const asRead = ({ person, read }: Waiting) => ({ person: person.id, read });
  const agree = (to: readonly Waiting[]) => {
    const [only] = to;
    const says = to.length === 1 && only ? words.said(only.person.name) : words.saidAll(to.length);
    const accounts = to.map(asRead);
    const send = () => api.post("/apps/{app}/provisioning/waiting/yes", params, { accounts });
    return answer(to, send, says);
  };
  const sayNotTheirs = (of: Waiting) => {
    const send = () => api.post("/apps/{app}/provisioning/waiting/not-theirs", params, asRead(of));
    return answer([of], send, words.notTheirsToo.said(of.person.name));
  };

  // Where all that is listed waits for no answer, nobody is asked anything.
  const isAllElse = read.length > 0 && all.length === 0 && list.more === undefined;
  if (one === undefined && said === undefined && isAllElse) return null;
  return (
    <div className="stack-tight">
      <h3>{words.title}</h3>
      {said !== undefined && <p role="status">{said}</p>}
      <Loaded of={list.load} what={words.title} rows={3}>
        {() => {
          if (one === undefined && list.more !== undefined)
            return (
              <ActionButton label={words.further} busyLabel={words.asking} action={list.more} />
            );
          if (one === undefined) return <p>{words.empty}</p>;
          const at = placeOf(one, all);
          return (
            <Question
              key={shown}
              one={one}
              is={is}
              many={is.waiting - undone}
              at={at}
              title={box}
              isInPlace={isInPlace}
              isOver={at < 0}
              alike={alikeTo(one, all)}
              agree={agree}
              sayNotTheirs={() => sayNotTheirs(one)}
              ask={ask}
              goOn={() => {
                setSaid(undefined);
                goTo(first);
              }}
              next={
                (all.length < 2 && list.more === undefined) || at < 0
                  ? undefined
                  : async () => {
                      setSaid(undefined);
                      // At the end of what was read the rest is read first, and the next press goes on into it.
                      if (at + 1 === all.length && list.more !== undefined) await list.more();
                      else goTo(all[at + 1] ?? first);
                    }
              }
            />
          );
        }}
      </Loaded>
    </div>
  );
};

const Question = ({
  one,
  is,
  many,
  at,
  title,
  isInPlace,
  isOver,
  alike,
  agree,
  sayNotTheirs,
  ask,
  goOn,
  next,
}: {
  one: Waiting;
  is: Provisioning;
  /** How many questions there are. */
  many: number;
  at: number;
  title: React.RefObject<HTMLHeadingElement | null>;
  isInPlace: boolean;
  isOver: boolean;
  alike: Waiting[];
  agree: (to: readonly Waiting[]) => Promise<void>;
  sayNotTheirs: () => Promise<void>;
  ask: () => Promise<unknown>;
  goOn: () => void;
  next: (() => Promise<void>) | undefined;
}) => {
  const { show } = useOpen();
  const anew = usePressedAnew(isInPlace, title);
  /** The dialog of the other answer was open when this was not what is asked any more. */
  const [gone, setGone] = useState<string>();
  const goneLine = useRef<HTMLParagraphElement>(null);
  useEffect(() => {
    if (gone !== undefined) moveFocus(goneLine.current);
  }, [gone]);
  const { gone: undone, unsure } = words.notTheirsToo;
  const onGone = (isUnsure: boolean) => setGone(isUnsure ? unsure(one.person.name) : undone);
  const app = is.app.title;
  const asked = askedOf(one);
  const yes = yesOf(one);
  const why = one.step?.why;
  const forGood = asked === "delete";
  return (
    <div className="question stack-tight" {...anew}>
      <div className="question-ask waiting">
        {!isOver && <p>{words.place(at + 1, Math.max(many, at + 1))}</p>}
        <h4 ref={title} tabIndex={-1}>
          {questionOf(one, app)}
        </h4>
      </div>
      <Sides one={one} app={app} />
      <Lost one={one} app={app} />
      {why != null && (
        <p>
          {why.detail} {why.fix}
        </p>
      )}
      {one.said_not_theirs && why?.code !== "not_theirs" && (
        <p>
          {words.saidNotTheirs(one.person.name)} {yes !== undefined && words.takesBack}
        </p>
      )}
      {forGood && <p>{words.forGood}</p>}
      {one.others.length > 0 && <p>{words.others(one.others.map((who) => who.name))}</p>}
      <p className="soft">{words.since(moment(one.since))}</p>
      {isOver ? (
        <>
          <p ref={goneLine} tabIndex={-1} role="status">
            {words.meanwhile} {gone}
          </p>
          <div className="buttons">
            <Button onClick={goOn}>{words.goOn}</Button>
          </div>
        </>
      ) : (
        <>
          {isAboveTheirRole(one) && <WhoMay role={one.needs_role} />}
          {yes !== undefined && one.may_answer && (
            <ActionButton
              tone={forGood ? "danger" : "main"}
              label={yes}
              busyLabel={words.saying}
              action={() => agree([one])}
            />
          )}
          {yes === undefined && (
            <ActionButton label={words.lookAgain} busyLabel={words.asking} action={ask}>
              {why?.code === "no_full_name" && (
                <Button onClick={() => show(`person.${one.person.id}`)}>
                  {words.openPerson(one.person.name)}
                </Button>
              )}
            </ActionButton>
          )}
          {one.may_say_not_theirs && (
            <NotTheirs one={one} app={app} say={sayNotTheirs} onGone={onGone} />
          )}
          {next !== undefined && (
            <>
              <ActionButton label={words.next} busyLabel={words.asking} action={next} />
              <p className="help">{words.skipped}</p>
            </>
          )}
          {alike.length > 0 && <Alike one={one} alike={alike} app={app} agree={agree} />}
        </>
      )}
    </div>
  );
};

/** The other answer. The page has no way back from it, so what comes of it is said before. */
const NotTheirs = ({
  one,
  app,
  say,
  onGone,
}: {
  one: Waiting;
  app: string;
  say: () => Promise<void>;
  onGone: (isUnsure: boolean) => void;
}) => {
  const its = words.notTheirsToo;
  const { name } = one.person;
  const closes = one.answer === "turn_off" || one.answer === "delete";
  return (
    <div className="buttons">
      <Confirm
        tone="plain"
        trigger={its.trigger}
        title={its.ask(name)}
        lost={[
          closes ? its.staysOf(name, app) : its.stays(name, app),
          its.again(name),
          ...(!closes && hasTheirAddress(one) ? [its.noOther(name)] : []),
        ]}
        isLoss={false}
        note={its.nothing(app)}
        yes={{ label: its.yes(name), busyLabel: its.busy, action: say }}
        no={its.no}
        onGone={onGone}
      />
    </div>
  );
};
type Had = { name: string; address: string };

/** Who it is here and what the app says, before anything can be pressed. */
const Sides = ({ one, app }: { one: Waiting; app: string }) =>
  one.had_by === null ? (
    <Both one={one} app={app} />
  ) : (
    <BothOfTwo one={one} app={app} had={one.had_by} />
  );

/** The question names whoever had it, and not which address in the account is theirs. */
const BothOfTwo = ({ one, app, had }: { one: Waiting; app: string; had: { id: string } }) => {
  const { load } = useRead("/people/{person}", { person: had.id });
  return <Both one={one} app={app} had={load.state === "ready" ? load.value : undefined} />;
};

const Both = ({ one, app, had }: { one: Waiting; app: string; had?: Had | undefined }) => {
  const account = one.step?.account ?? null;
  const addresses = addressesIn(one);
  // What is closed is not changed beside that, and what is said of it stands in the question.
  const closes = one.answer === "turn_off" || one.answer === "delete";
  const changes = (one.step?.changes ?? []).filter(({ field }) => field !== "external_id");
  return (
    <div className="sides">
      <section>
        <h5>{words.here}</h5>
        <p>
          <Handle kind="person" id={one.person.id} name={one.person.name} />
        </p>
        <p>
          <bdi>{one.address ?? words.noAddress}</bdi>
        </p>
      </section>
      <section>
        <h5>{words.there(app)}</h5>
        {account === null ? (
          addresses.length === 0 && <p>{words.noAccount}</p>
        ) : (
          <dl>
            <Said label={words.labels.name}>{account.name}</Said>
            <Said label={words.labels.user}>{account.user_name}</Said>
          </dl>
        )}
        {addresses.length > 0 && (
          <dl>
            <dt>{words.labels.addresses}</dt>
            {addresses.map((address) => {
              const strange = strangeIn(one, address, had);
              return (
                <dd key={address}>
                  <bdi>{address}</bdi>
                  {strange !== undefined && <b className="strange"> {strange}</b>}
                </dd>
              );
            })}
          </dl>
        )}
        {account !== null && (
          <dl>
            <Said label={words.labels.id}>{account.id}</Said>
            {one.step?.why?.code === "another_id" && (
              <Said label={words.labels.other}>{account.external_id}</Said>
            )}
          </dl>
        )}
        {account !== null && !account.open && <p>{words.closed}</p>}
      </section>
      {!closes && one.answer !== null && changes.length > 0 && (
        <section className="sides-after">
          <h5>{words.after}</h5>
          <Changed of={changes} />
        </section>
      )}
    </div>
  );
};

const Said = ({ label, children }: { label: string; children: ReactNode }) =>
  children === null || children === "" ? null : (
    <>
      <dt>{label}</dt>
      <dd>
        <bdi>{children}</bdi>
      </dd>
    </>
  );

/** What took the app from them, of somebody who is to have no account any more. */
const Lost = ({ one, app }: { one: Waiting; app: string }) => {
  const { show } = useOpen();
  const may = useOrganization().may("read_audit_log");
  const { lost, person } = one;
  if (lost === null) return null;
  return (
    <p>
      {words.lost(person.name, app, moment(lost.at), lost.group)}{" "}
      {lost.by !== null && <>{words.by(lost.by)} </>}
      {may && (
        <button type="button" className="link-button" onClick={() => show(`entry.${lost.entry}`)}>
          {words.entry}
        </button>
      )}
    </p>
  );
};

/** In place of a button that would be refused. */
const WhoMay = ({ role }: { role: Waiting["needs_role"] }) => {
  const people = useList("/people", {});
  // The names only where all of them were read, or one who is missing would seem to be no owner.
  const isAll = people.load.state === "ready" && people.more === undefined;
  const everybody = people.load.state === "ready" && isAll ? people.load.value : [];
  const owners = role === "owner" ? everybody.filter((one) => one.roles.includes("owner")) : [];
  return (
    <p>
      {role === "owner" ? words.who.owner : words.who.other}
      {owners.length > 0 && <> {words.owners}</>}
      {owners.map((one) => (
        <span key={one.id}>
          {" "}
          <Handle kind="person" id={one.id} name={one.name} />
        </span>
      ))}
    </p>
  );
};

/** Those that are asked the same, each with both sides. None is ticked before somebody does it. */
const Alike = ({
  one,
  alike,
  app,
  agree,
}: {
  one: Waiting;
  alike: Waiting[];
  app: string;
  agree: (to: readonly Waiting[]) => Promise<void>;
}) => {
  /** By what was read of each: whatever changed meanwhile is ticked no more. */
  const [ticked, setTicked] = useState<readonly string[]>([]);
  const those = alike.filter((other) => ticked.includes(other.read));
  const isAll = those.length === alike.length;
  return (
    <details className="looked-kind">
      <summary>{words.alike(alike.length)}</summary>
      <div className="stack-tight">
        <div className="buttons">
          <Button onClick={() => setTicked(isAll ? [] : alike.map((other) => other.read))}>
            {isAll ? words.noneOfThem : words.all}
          </Button>
        </div>
        <Checks
          name="alike"
          legend={questionOf(one, app)}
          help={words.alikeHelp}
          under
          value={ticked}
          onChange={setTicked}
          options={alike.map((other) => ({
            id: other.read,
            label: `${other.person.name}, ${other.address ?? words.noAddress}`,
            note: rowOf(other, app),
          }))}
        />
        <ActionButton
          tone="main"
          label={yesToAll(one, those.length)}
          busyLabel={words.saying}
          action={() => {
            if (those.length > 0) return agree(those);
            throw new ProblemError({ code: "value_missing", title: words.tickOne, detail: "" });
          }}
        />
      </div>
    </details>
  );
};
