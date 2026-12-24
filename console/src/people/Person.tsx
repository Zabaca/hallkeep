import { useOrganization } from "../api/organization.ts";
import { useList, useRead } from "../api/read.ts";
import { Line, Lines } from "../app/Lines.tsx";
import { Handle, Section, Thing } from "../app/Page.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import { Values } from "../kit/Values.tsx";
import { ready } from "../lib/load.ts";
import { dayName } from "../lib/time.ts";
import { HappenedTo } from "../log/Happened.tsx";
import { words } from "./Person.words.ts";

export default function Person({ id }: { id: string }) {
  const organization = useOrganization();
  const person = useRead("/people/{person}", { person: id });
  const access = useList("/access", {}, { person: id });
  const day = (at: string) => dayName(new Date(at), new Date());
  return (
    <Thing of={person.load} kind={words.kind} title={(it) => it.name} under={(it) => it.address}>
      {(it) => (
        <>
          {it.ended_at !== null && <p>{words.left}</p>}
          <Values
            label={words.facts}
            of={ready([
              { label: words.roles, value: it.roles.join(", ") || "member" },
              { label: words.joined, value: day(it.joined_at) },
              ...(it.ended_at === null ? [] : [{ label: words.ended, value: day(it.ended_at) }]),
            ])}
          />
          <Section title={words.groups.title}>
            <Loaded
              of={ready(it.groups)}
              what={words.groups.title}
              empty={{ title: words.groups.none }}
            >
              {(groups) => (
                <Lines label={words.groups.title}>
                  {groups.map((group) => (
                    <Line key={group.id}>
                      <Handle kind="group" id={group.id} name={group.title} />
                    </Line>
                  ))}
                </Lines>
              )}
            </Loaded>
          </Section>
          <Section title={words.apps.title}>
            <Loaded of={access.load} what={words.apps.title} empty={{ title: words.apps.none }}>
              {(all) => (
                <Lines label={words.apps.title}>
                  {all.map(({ id: grant, app, role }) => (
                    <Line key={grant}>
                      <Handle kind="app" id={app.id} name={app.title} />
                      {role !== null && <span className="soft"> {words.as(role)}</span>}
                    </Line>
                  ))}
                </Lines>
              )}
            </Loaded>
          </Section>
          {organization.may("read_audit_log") && (
            <Section title={words.lately}>
              <HappenedTo id={id} />
            </Section>
          )}
        </>
      )}
    </Thing>
  );
}
