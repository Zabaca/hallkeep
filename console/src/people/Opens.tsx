import type { ReactNode } from "react";
import type { Answer } from "../api/client.ts";
import { useList } from "../api/read.ts";
import { Line, Lines } from "../app/Lines.tsx";
import { Handle, Section } from "../app/Page.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import { byName } from "../lib/by-name.ts";
import { More } from "../log/Happened.tsx";
import { words } from "./Person.words.ts";

type Opening = Answer<"get", "/people/{person}/apps">["items"][number];

const text = words.opens;

/** By which access they have it: through a group, or given to them. */
const how = (opening: Opening): string =>
  opening.access
    .map(({ group }) => (group === null ? text.given : text.through(group.title)))
    .join(", ");

/** What they can open, and what was given to them that does not open. */
export const Opens = ({
  id,
  noneHelp = text.noneHelp,
  children,
}: {
  id: string;
  noneHelp?: string | undefined;
  /** What can be done about it, under the list. */
  children?: ReactNode;
}) => {
  const opens = useList("/people/{person}/apps", { person: id }, { opens: true });
  const not = useList("/people/{person}/apps", { person: id }, { opens: false });
  const refused = not.load.state === "ready" ? not.load.value : [];
  const given = refused.filter((one) => one.access.length > 0);
  const count = opens.load.state === "ready" ? opens.load.value.length : undefined;
  return (
    <>
      <Section title={text.title(count === 0 ? undefined : count, opens.more !== undefined)}>
        <Loaded
          of={opens.load}
          what={text.title(undefined, false)}
          empty={{ title: text.none, children: noneHelp }}
        >
          {(all) => (
            <Lines label={text.title(undefined, false)}>
              {byName(all, (one) => one.app.title).map((one) => (
                <Line key={one.app.id}>
                  <Handle kind="app" id={one.app.id} name={one.app.title} />
                  <span className="soft">
                    {" "}
                    {how(one)}
                    {one.roles.length > 0 && ` ${text.as(one.roles.join(", "))}`}
                  </span>
                </Line>
              ))}
            </Lines>
          )}
        </Loaded>
        <More of={opens} />
        {children}
      </Section>
      {given.length > 0 && (
        <Section title={text.refused}>
          <Lines label={text.refused}>
            {byName(given, (one) => one.app.title).map((one) => (
              <Line key={one.app.id}>
                <Handle kind="app" id={one.app.id} name={one.app.title} />
                <span className="soft"> {one.reason?.detail}</span>
              </Line>
            ))}
          </Lines>
        </Section>
      )}
    </>
  );
};
