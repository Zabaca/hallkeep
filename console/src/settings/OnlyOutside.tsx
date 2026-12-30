import { useRef, useState } from "react";
import { useApi, useOrganization } from "../api/organization.ts";
import { type Read, readAgain, useAll, useRead } from "../api/read.ts";
import { Section } from "../app/Page.tsx";
import { ActionButton } from "../kit/Button.tsx";
import { Checks } from "../kit/Form.tsx";
import { ProblemView } from "../kit/ProblemView.tsx";
import { moveFocus } from "../lib/focus.ts";
import { say } from "../lib/say.ts";
import { useTouches } from "./Effect.tsx";
import { words as counts } from "./Effect.words.ts";
import { words as text } from "./OnlyOutside.words.ts";
import { onlyOutside, outsideNames } from "./only-outside.ts";
import type { Rules } from "./usual.ts";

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
  // Untouched, it is what stands.
  const [ticked, setTicked] = useState<readonly string[]>();
  const box = useRef<HTMLDivElement>(null);

  const listed = owners.load.state === "ready" ? owners.load.value : undefined;
  const on = logins.load.state === "ready" ? logins.load.value.logins : undefined;
  const { all, untimed, name } = outsideNames(on ?? [], text.other);
  const withMe = (ids: readonly string[]) => [...new Set([...ids, me])];
  // Whoever changes the names is one of them. Before that, what stands is shown as it is.
  const standing = stands ? rules.owners_with_passkey : withMe(rules.owners_with_passkey);
  const chosen = ticked === undefined ? standing : withMe(ticked);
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
    await api.patch("/rules", {}, change, { version: read.version });
    say(stands ? text.saved : text.made(name));
    await readAgain();
    setTicked(undefined);
    moveFocus(thing);
  };

  const notYet = said?.problem;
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
              ...(said.touches && said.touches.joined_lately > 0
                ? [counts.joined(said.touches.joined_lately)]
                : []),
            ];
    return [...counted, text.atOnce(name), ...app];
  };

  const shown = lines();
  return (
    <div ref={box}>
      <Section title={text.title(name)}>
        {stands ? <p>{text.stands(name)}</p> : <p>{text.start(name)}</p>}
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
              onChange={setTicked}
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
                    <p>{notYet.detail}</p>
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
            {changed && notYet === undefined && said !== undefined && (
              <ActionButton
                tone="main"
                label={stands ? text.save : text.make(name)}
                busyLabel={text.making}
                action={save}
              />
            )}
            {stands && <p>{text.back}</p>}
          </>
        )}
      </Section>
    </div>
  );
};
