import { type ReactNode, useRef, useState } from "react";
import { useApi, useOrganization } from "../api/organization.ts";
import { type Read, readAgain, useAll, useRead } from "../api/read.ts";
import { Section } from "../app/Page.tsx";
import { usePressedAnew } from "../apps/provisioning/use-pressed-anew.ts";
import { ActionButton } from "../kit/Button.tsx";
import { Checks } from "../kit/Form.tsx";
import { ProblemView } from "../kit/ProblemView.tsx";
import { moveFocus } from "../lib/focus.ts";
import { ProblemError } from "../lib/problem.ts";
import { say } from "../lib/say.ts";
import { useTouches } from "./Effect.tsx";
import { words as counts } from "./Effect.words.ts";
import { words as text } from "./OnlyOutside.words.ts";
import { laidOver, onlyOutside, outsideNames, type Ticks, ticksOf } from "./only-outside.ts";
import type { Rules } from "./usual.ts";

/** A button that may stand where one was just pressed: a second press is not meant for it. */
const Anew = ({ isInPlace, children }: { isInPlace: boolean; children: ReactNode }) => {
  const box = useRef<HTMLDivElement>(null);
  const guard = usePressedAnew(isInPlace, box);
  return (
    <div ref={box} {...guard}>
      {children}
    </div>
  );
};

/**
 * Everybody has to come through the outside login, but for the owners who are named. All that it does is said above the
 * button, which is the yes, held to the version that the page shows.
 */
export const OnlyOutside = ({ rules, read }: { rules: Rules; read: Read<Rules> }) => {
  const api = useApi();
  const organization = useOrganization();
  const me = organization.caller.id;
  const owner = organization.role === "owner";
  const stands = onlyOutside(rules.methods);
  const owners = useAll("/people", {}, { role: "owner" });
  const logins = useRead("/outside-logins", {});
  const [ticks, setTicks] = useState<Ticks>({});
  /** A Save found that somebody else had saved first. */
  const [meanwhile, setMeanwhile] = useState(false);
  const changedSaid = useRef<HTMLParagraphElement>(null);
  const box = useRef<HTMLDivElement>(null);

  const listed = owners.load.state === "ready" ? owners.load.value : undefined;
  const on = logins.load.state === "ready" ? logins.load.value.logins : undefined;
  const { all, untimed, name } = outsideNames(on ?? [], text.other);
  const withMe = (ids: readonly string[]) => [...new Set([...ids, me])];
  // Whoever changes the names is one of them. Before that, what stands is shown as it is.
  const standing = stands ? rules.owners_with_passkey : withMe(rules.owners_with_passkey);
  const laid = laidOver(standing, ticks);
  const chosen = Object.keys(ticks).length === 0 ? laid : withMe(laid);
  // Who is no owner any more cannot be named.
  const named = (listed ?? []).filter((one) => chosen.includes(one.id)).map((one) => one.id);
  const changed =
    !stands ||
    named.length !== rules.owners_with_passkey.length ||
    named.some((id) => !rules.owners_with_passkey.includes(id));
  const change = { methods: ["outside_login" as const], owners_with_passkey: named };
  const ready = owner && listed !== undefined && on !== undefined;
  const key = ready && changed ? JSON.stringify(change) : undefined;
  const { said, again } = useTouches(key, read.version);

  const failed = [owners.load, logins.load].find((load) => load.state === "failed");
  const save = async () => {
    // The button goes with it, so the focus goes to the top of what then stands here.
    const thing = box.current?.closest<HTMLElement>(".leaf-thing");
    setMeanwhile(false);
    try {
      await api.patch("/rules", {}, change, { version: read.version });
    } catch (thrown) {
      if (!(thrown instanceof ProblemError && thrown.problem.code === "version_old")) throw thrown;
      // Read again, and not sent again: the yes was for what stood here before.
      await readAgain();
      setMeanwhile(true);
      requestAnimationFrame(() => moveFocus(changedSaid.current));
      return;
    }
    say(stands ? text.saved : text.made(name));
    await readAgain();
    setTicks({});
    moveFocus(thing);
  };

  const notYet = said?.problem;
  const apart = said?.touches;
  const never = said?.touches?.then.no_way;
  const lines = (): string[] => {
    const app = untimed.length > 0 ? [text.anew(all(untimed), untimed.length > 1)] : [];
    if (stands) return app;
    const counted =
      said === undefined
        ? [counts.counting]
        : never === undefined
          ? [counts.notCounted]
          : [
              never > 0 ? text.never(never, name) : text.everybody(name),
              ...(apart && apart.joined_lately > 0 ? [counts.joined(apart.joined_lately)] : []),
              ...(apart && apart.address_not_said > 0
                ? [counts.notSaid(apart.address_not_said)]
                : []),
            ];
    return [...counted, text.atOnce(name), ...app];
  };

  const shown = lines();
  return (
    <div ref={box}>
      <Section title={text.title(name)}>
        {stands ? (
          <p>{text.stands(name)}</p>
        ) : (
          <p>{text.start(name, rules.methods.includes("outside_login_of_app"))}</p>
        )}
        {!owner && <p>{stands ? text.ownerChanges(name) : text.owner}</p>}
        {owner && stands && !rules.owners_with_passkey.includes(me) && <p>{text.notYou(name)}</p>}
        {failed?.state === "failed" && <ProblemView problem={failed.problem} />}
        {ready && (
          <>
            <p>{text.away(name)}</p>
            <Checks
              name="owners_with_passkey"
              legend={text.owners(name)}
              help={text.ask}
              value={chosen}
              onChange={(value) => {
                setMeanwhile(false);
                setTicks(
                  ticksOf(
                    standing,
                    value,
                    listed.map((one) => one.id),
                  ),
                );
              }}
              under
              options={listed.map((one) => ({
                id: one.id,
                label: one.id === me ? text.you(one.name) : one.name,
                note: one.address,
                fixed: one.id === me && chosen.includes(me),
              }))}
            />
            {(notYet !== undefined || shown.length > 0) && (
              <div className="effect" role="status">
                <h3>{text.does}</h3>
                {notYet === undefined ? (
                  shown.map((line) => <p key={line}>{line}</p>)
                ) : (
                  <>
                    {/* Nothing was pressed yet, so there is nothing that was not changed. */}
                    <p>{notYet.detail.replace(" Nothing was changed.", "")}</p>
                    <p>{notYet.code === "only_outside_not_ready" ? text.how(name) : notYet.fix}</p>
                  </>
                )}
                {shown.includes(counts.notCounted) && (
                  <ActionButton
                    label={counts.again}
                    busyLabel={counts.counting}
                    action={async () => again()}
                  />
                )}
              </div>
            )}
            {meanwhile && (
              <p role="status" tabIndex={-1} ref={changedSaid}>
                {text.meanwhile}
              </p>
            )}
            {changed && notYet === undefined && said !== undefined && (
              <Anew isInPlace={meanwhile}>
                <ActionButton
                  tone="main"
                  label={stands ? text.save : text.make(name)}
                  busyLabel={text.making}
                  action={save}
                />
              </Anew>
            )}
            {stands && <p>{text.back}</p>}
          </>
        )}
      </Section>
    </div>
  );
};
