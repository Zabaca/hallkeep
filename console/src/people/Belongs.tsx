import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { readAgain, useInLists, useList } from "../api/read.ts";
import { Line, Lines } from "../app/Lines.tsx";
import { Handle, Section } from "../app/Page.tsx";
import { byName } from "../lib/by-name.ts";
import { More } from "../log/Happened.tsx";
import { words } from "./Person.words.ts";
import "./people.css";

type Person = Answer<"get", "/people/{person}">;

const text = words.groups;

/** Their groups, with taking them out and putting them in for whoever may. */
export const Belongs = ({ person }: { person: Person }) => {
  const api = useApi();
  const may = useOrganization().may("manage_groups");
  const inLists = useInLists();

  const out = async (group: string) => {
    await api.remove("/groups/{group}/members/{person}", { group, person: person.id });
    inLists("/groups/{group}/members", (all) => all.filter((one) => one.id !== person.id), {
      group,
    });
    readAgain();
  };

  return (
    <Section title={text.title}>
      {person.groups.length === 0 ? (
        <p className="soft">{text.none}</p>
      ) : (
        <Lines label={text.title}>
          {byName(person.groups, (group) => group.title).map((group) => (
            <Line
              key={group.id}
              act={
                may
                  ? {
                      label: text.remove,
                      said: text.removeSaid(group.title),
                      busyLabel: text.removing,
                      action: () => out(group.id),
                    }
                  : undefined
              }
            >
              <Handle kind="group" id={group.id} name={group.title} />
            </Line>
          ))}
        </Lines>
      )}
      {may && <PutIn person={person} />}
    </Section>
  );
};

/** Read only once it is opened, so that the page does not wait for it. */
const PutIn = ({ person }: { person: Person }) => (
  <details className="more">
    <summary>{text.put}</summary>
    <Others person={person} />
  </details>
);

const Others = ({ person }: { person: Person }) => {
  const api = useApi();
  const groups = useList("/groups", {});
  if (groups.load.state !== "ready") return null;
  const others = groups.load.value.filter(
    (group) => !person.groups.some((one) => one.id === group.id),
  );
  if (others.length === 0 && groups.more === undefined) return <p>{text.all}</p>;
  return (
    <>
      <Lines label={text.groups}>
        {byName(others, (group) => group.title).map((group) => (
          <Line
            key={group.id}
            act={{
              label: text.putIn,
              said: text.putInSaid(group.title),
              busyLabel: text.putting,
              action: async () => {
                const body = { person: person.id };
                await api.post("/groups/{group}/members", { group: group.id }, body);
                readAgain();
              },
            }}
          >
            <Handle kind="group" id={group.id} name={group.title} />
          </Line>
        ))}
      </Lines>
      <More of={groups} />
    </>
  );
};
