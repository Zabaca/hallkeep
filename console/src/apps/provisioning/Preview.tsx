import { type ReactNode, useEffect, useRef, useState } from "react";
import { useApi } from "../../api/organization.ts";
import { type Read, readAgain, useList } from "../../api/read.ts";
import { Lines } from "../../app/Lines.tsx";
import { Handle } from "../../app/Page.tsx";
import { ActionButton, Button } from "../../kit/Button.tsx";
import { Checks } from "../../kit/Form.tsx";
import { Loaded } from "../../kit/Loaded.tsx";
import { moveFocus } from "../../lib/focus.ts";
import { ProblemError } from "../../lib/problem.ts";
import { More } from "../../log/Happened.tsx";
import { moment, until } from "../../people/moment.ts";
import { words } from "./Accounts.words.ts";
import { Changed } from "./Changed.tsx";
import {
  areFew,
  changesShown,
  type Kind,
  kindsIn,
  type Preview as Last,
  type Line,
  type Look,
  type Provisioning,
  takesYes,
  yesTo,
} from "./looked.ts";

/** How many of a kind are read at once. */
export const PAGE = 50;

/**
 * What would be done, in numbers that open, and the one yes to it. When the accounts were read again, the new ones do not
 * take its place by themselves: whoever has read it would say yes to others.
 */
export const Preview = ({
  is,
  last,
  look,
  ask,
  onYes,
  deletions,
}: {
  is: Provisioning;
  last: Last;
  look: Read<Look>;
  ask: () => Promise<unknown>;
  onYes: () => void;
  /** Shown where there is nothing but them to say yes to. */
  deletions: ReactNode;
}) => {
  const api = useApi();
  const app = is.app;
  /** The one that they have before them. The API keeps no older one. */
  const [read, setRead] = useState(last.id);
  const [ticked, setTicked] = useState(false);
  /** By its id: the API has said that it is not what would be done any more. */
  const [outdated, setOutdated] = useState<string>();
  const isOver = useIsOver(last.good_until);
  const isOld = isOver || outdated === last.id;
  const says = useRef<HTMLParagraphElement>(null);
  const top = useRef<HTMLHeadingElement>(null);
  // The button that said yes is gone by then, and the focus with it.
  useEffect(() => {
    if (outdated !== undefined) moveFocus(says.current);
  }, [outdated]);
  const kinds = kindsIn(last.counts);
  const few = areFew(last.counts);
  const yes = yesTo(last.counts, app.title, is.state === "setting_up");
  const closes = last.counts.turn_off;

  const agree = async () => {
    if (closes > 0 && !ticked) {
      throw new ProblemError({ code: "value_missing", title: words.tickFirst, detail: "" });
    }
    try {
      const at = { app: app.id, preview: last.id };
      const path = "/apps/{app}/provisioning/preview/{preview}/yes";
      look.put(await api.post(path, at, { part: "usual" }));
    } catch (thrown) {
      if (thrown instanceof ProblemError && thrown.problem.code === "preview_outdated") {
        return setOutdated(last.id);
      }
      throw thrown;
    }
    onYes();
    readAgain();
  };

  const title = (
    <h3 ref={top} tabIndex={-1}>
      {words.preview}
    </h3>
  );
  if (read !== last.id) {
    return (
      <div className="stack-tight">
        {title}
        <p role="status">{words.replaced}</p>
        <div className="buttons">
          <Button
            tone="main"
            onClick={() => {
              setTicked(false);
              setRead(last.id);
              moveFocus(top.current);
            }}
          >
            {words.seeNew}
          </Button>
        </div>
      </div>
    );
  }
  return (
    <div className="stack-tight">
      {title}
      <p>
        {words.readAt(moment(last.made_at))} {!isOld && words.until(until(last.good_until))}
      </p>
      {isOld && (
        <p ref={says} tabIndex={-1}>
          {isOver ? words.old : words.outdated}
        </p>
      )}
      {last.unread > 0 && <p>{words.unread(app.title, last.unread)}</p>}
      {last.left_out > 0 && <p>{words.leftOut(app.title, last.left_out)}</p>}
      {kinds.length === 0 && <p>{words.none}</p>}
      {kinds.length > 0 && (
        <div className="looked">
          {kinds.map((kind) => (
            <Counted key={`${last.id} ${kind}`} is={is} last={last} kind={kind} few={few} />
          ))}
        </div>
      )}
      {!isOld && yes === undefined && (last.counts.delete > 0 ? deletions : <p>{words.nothing}</p>)}
      {!isOld && yes !== undefined && (
        <>
          {closes > 0 && (
            <Checks
              name="closes"
              legend={words.kinds.turn_off(closes)}
              value={ticked ? ["on"] : []}
              onChange={(value) => setTicked(value.includes("on"))}
              options={[{ id: "on", label: words.loses(app.title, closes) }]}
            />
          )}
          <ActionButton tone="main" label={yes} busyLabel={words.saying} action={agree} />
        </>
      )}
      <ActionButton
        tone={isOld ? "main" : "plain"}
        label={words.again}
        busyLabel={words.asking}
        action={ask}
      />
    </div>
  );
};

/** Whether that time has come, also while nobody touches the page. */
export const useIsOver = (at: string): boolean => {
  const left = Date.parse(at) - Date.now();
  const [, setSeen] = useState(at);
  useEffect(() => {
    if (left <= 0) return;
    const timer = setTimeout(() => setSeen(`over ${at}`), left + 1);
    return () => clearTimeout(timer);
  }, [at, left]);
  return left <= 0;
};

/** One number. Whose it is, is read when somebody opens it, or at once where there are few. */
export const Counted = ({
  is,
  last,
  kind,
  few,
}: {
  is: Provisioning;
  last: Last;
  kind: Kind;
  few: boolean;
}) => {
  const [open, setOpen] = useState(few);
  const box = useRef<HTMLDetailsElement>(null);
  const about = words.about[kind](is.deletions_in_a_day, is.app.title);
  const waits = kind === "asks";
  // Of an address that is taken, the title says it already.
  const denied = kind === "address_taken" ? 0 : last.said_not_theirs[kind];
  return (
    <details
      ref={box}
      className="looked-kind"
      open={few}
      onToggle={() => setOpen(box.current?.open === true)}
    >
      <summary className={waits ? "waiting" : undefined}>
        {words.kinds[kind](last.counts[kind])}
        {denied > 0 && `. ${words.denied(denied)}`}
      </summary>
      <div className="stack-tight">
        {about !== "" && <p className="soft">{about}</p>}
        {open && <Whose app={is.app} preview={last.id} kind={kind} />}
      </div>
    </details>
  );
};

const Whose = ({
  app,
  preview,
  kind,
}: {
  app: Provisioning["app"];
  preview: string;
  kind: Kind;
}) => {
  const path = "/apps/{app}/provisioning/preview/{preview}/lines";
  const lines = useList(path, { app: app.id, preview }, { kind }, PAGE);
  return (
    <>
      <Loaded of={lines.load} what={words.title(app.title)} rows={2}>
        {(all) => (
          <Lines label={words.title(app.title)}>
            {all.map((line, at) => (
              // biome-ignore lint/suspicious/noArrayIndexKey: a preview never changes, and an account can be nobody's
              <li key={at}>
                <Side line={line} kind={kind} app={app.title} />
              </li>
            ))}
          </Lines>
        )}
      </Loaded>
      <More of={lines} label={words.more} />
    </>
  );
};

/** Whoever it is here, and beside them what the app says. Nobody here wrote that, so it is set apart from our words. */
const Side = ({ line, kind, app }: { line: Line; kind: Kind; app: string }) => {
  const { person, address, step } = line;
  const account = step?.account ?? null;
  const changes = changesShown(line);
  return (
    <div className="line-what looked-line">
      {person !== null && (
        <p>
          <Handle kind="person" id={person.id} name={person.name} />{" "}
          {address !== null && <bdi className="soft">{address}</bdi>}
        </p>
      )}
      {account !== null && (
        <p>
          {person !== null && <span className="soft">{words.there(app)} </span>}
          <bdi>{account.name ?? words.noName}</bdi>{" "}
          <bdi className="soft">{account.user_name || account.addresses.join(", ")}</bdi>
          {!account.open && <span className="soft"> {words.closed}</span>}
        </p>
      )}
      {/* Of an address that is taken, the title says it already. */}
      {line.said_not_theirs && person !== null && kind !== "address_taken" && (
        <p>
          {words.saidNotTheirs(person.name)} {takesYes(kind) && words.takesBack}
        </p>
      )}
      <Changed of={changes} />
      {step?.strange.map((one) => (
        <p key={one.address}>{words.strange(one.address)}</p>
      ))}
      {line.others.length > 0 && (
        <p>{words.others(line.others.map((one) => one.name).join(", "))}</p>
      )}
      {step?.why != null && <p>{step.why.detail}</p>}
    </div>
  );
};
