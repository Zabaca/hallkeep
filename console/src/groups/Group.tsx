import { useApi, useOrganization } from "../api/organization.ts";
import { readAgain, useInLists, useList, useRead } from "../api/read.ts";
import { thingId } from "../app/areas.ts";
import { Line, Lines } from "../app/Lines.tsx";
import { Handle, Section, Thing } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { Confirm } from "../kit/Confirm.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import { byName } from "../lib/by-name.ts";
import { HappenedTo, More } from "../log/Happened.tsx";
import { GroupSettings } from "./GroupSettings.tsx";
import { words } from "./groups.words.ts";
import { PutIn } from "./PutIn.tsx";

/** How many names a question lists before it counts the rest. */
const NAMED = 5;

export default function Group({ id }: { id: string }) {
  const api = useApi();
  const organization = useOrganization();
  const inLists = useInLists();
  const { close, show } = useOpen();
  const group = useRead("/groups/{group}", { group: id });
  const members = useList("/groups/{group}/members", { group: id });
  const access = useList("/access", {}, { group: id });
  const invitations = useList("/invitations", {}, { state: "open" });
  const may = organization.may("manage_groups");
  const count = members.total;
  const apps = access.load.state === "ready" ? access.load.value.map(({ app }) => app.title) : [];
  const coming =
    invitations.load.state === "ready"
      ? invitations.load.value.filter((one) => one.groups.some((it) => it.id === id))
      : [];
  // In the order of the server, which sorts all of them by name.
  const people = members.load.state === "ready" ? members.load.value : [];
  // Two of the same name are told apart by their address.
  const named = (person: (typeof people)[number]) =>
    people.filter((one) => one.name === person.name).length > 1
      ? `${person.name} (${person.address})`
      : person.name;

  return (
    <Thing of={group.load} kind={words.kind} title={(it) => it.title} under={(it) => it.name}>
      {(it) => (
        <>
          {it.set_by_file !== null && <p>{words.byFile(it.set_by_file)}</p>}
          <Section title={words.members.title(count)}>
            <Loaded
              of={members.load}
              what={words.members.label}
              empty={{ title: words.members.none }}
            >
              {() => (
                <Lines label={words.members.label}>
                  {people.map((person) => (
                    <Line
                      key={person.id}
                      act={
                        may
                          ? {
                              label: words.members.remove,
                              said: words.members.removeSaid(person.name),
                              busyLabel: words.members.removing,
                              action: async () => {
                                const params = { group: id, person: person.id };
                                await api.remove("/groups/{group}/members/{person}", params);
                                inLists(
                                  "/groups/{group}/members",
                                  (all) => all.filter((one) => one.id !== person.id),
                                  { group: id },
                                );
                                inLists("/people", (all) =>
                                  all.map((one) =>
                                    one.id === person.id
                                      ? {
                                          ...one,
                                          groups: one.groups.filter((group) => group.id !== id),
                                        }
                                      : one,
                                  ),
                                );
                                readAgain();
                              },
                            }
                          : undefined
                      }
                    >
                      <Handle kind="person" id={person.id} name={person.name} />{" "}
                      <span className="soft">{person.address}</span>
                    </Line>
                  ))}
                </Lines>
              )}
            </Loaded>
            <More of={members} />
            {may && <PutIn group={it} />}
          </Section>

          {invitations.load.state === "loading" && <span data-coming hidden />}
          {coming.length > 0 && (
            <Section title={words.coming.title}>
              <Lines label={words.coming.title}>
                {coming.map((one) => (
                  <Line key={one.id}>
                    <button
                      type="button"
                      className="link-button"
                      onClick={() => show(thingId("invitation", one.id))}
                    >
                      {one.name ?? one.address}
                    </button>
                  </Line>
                ))}
              </Lines>
            </Section>
          )}

          <Section title={words.apps.title}>
            <Loaded of={access.load} what={words.apps.title} empty={{ title: words.apps.none }}>
              {(all) => (
                <Lines label={words.apps.title}>
                  {byName(all, (one) => one.app.title).map(({ id: grant, app, role }) => (
                    <Line key={grant}>
                      <Handle kind="app" id={app.id} name={app.title} />
                      {role !== null && <span className="soft"> {words.apps.as(role)}</span>}
                    </Line>
                  ))}
                </Lines>
              )}
            </Loaded>
            <More of={access} />
          </Section>

          {organization.may("read_audit_log") && (
            <Section title={words.lately}>
              <HappenedTo id={id} />
            </Section>
          )}

          <GroupSettings group={it} read={group} />

          {may &&
            count !== undefined &&
            access.load.state === "ready" &&
            // Not before the invitations are read: the question would leave them out.
            invitations.load.state !== "loading" && (
              <div className="buttons">
                <Confirm
                  trigger={words.remove.trigger}
                  title={words.remove.title(it.title)}
                  lost={[
                    words.remove.group,
                    ...(count === 0
                      ? []
                      : [words.remove.members(people.slice(0, NAMED).map(named), count)]),
                    ...(count === 0 || apps.length === 0
                      ? []
                      : [words.remove.apps(apps.join(", "), access.more !== undefined)]),
                    ...(coming.length === 0 ? [] : [words.remove.invitations(coming.length)]),
                    ...(invitations.load.state === "failed" ? [words.remove.unread] : []),
                    ...(invitations.more === undefined ? [] : [words.remove.notAll]),
                  ]}
                  yes={{
                    label: words.remove.yes(it.title),
                    busyLabel: words.remove.busy,
                    action: async () => {
                      await api.remove("/groups/{group}", { group: id });
                      inLists("/groups", (all) => all.filter((one) => one.id !== id));
                      close();
                      readAgain();
                    },
                  }}
                  no={words.remove.no(it.title)}
                />
              </div>
            )}
        </>
      )}
    </Thing>
  );
}
