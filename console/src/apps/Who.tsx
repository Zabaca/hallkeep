import { useEffect, useRef, useState } from "react";
import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { type ReadList, readAgain, useInLists, useList, useRead } from "../api/read.ts";
import { thingId } from "../app/areas.ts";
import { Line, Lines } from "../app/Lines.tsx";
import { Handle, Section } from "../app/Page.tsx";
import { useRefused } from "../app/Refused.tsx";
import { useOpen } from "../frame/use-open.ts";
import { Field } from "../kit/Form.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import { Name } from "../kit/Name.tsx";
import { byName } from "../lib/by-name.ts";
import { More } from "../log/Happened.tsx";
import { toName } from "../people/to-name.ts";
import { type AppRole, RoleChoice, useRoles } from "./Role.tsx";
import { words } from "./Who.words.ts";

const PAUSE = 200;
const MOST = 6;
/** How many groups are offered before anything is typed. */
const OFFERED = 4;

export const Who = ({
  app,
  title,
  step,
  calm,
  lacking,
  notLookedUp,
  onHere,
}: {
  /** Said once all of it has come: it grows until then, and would move whatever stood under it. */
  onHere: () => void;
  app: string;
  title: string;
  /** Who of those who may lacks a first or a last name, where the app needs them. */
  lacking: Lacking;
  /** That could not be looked up, which is not the same as nobody. */
  notLookedUp: boolean;
  /** Whether something else waits for the reader first. */
  calm: boolean;
  /** Its number among the steps of a new app. */
  step?: number | undefined;
}) => {
  const api = useApi();
  const organization = useOrganization();
  const inLists = useInLists();
  const access = useList("/access", {}, { app });
  const opens = useList("/apps/{app}/people", { app }, { opens: true });
  const roles = useRoles(app);
  /** What a role is called, by the short name that access has. */
  const called = (role: string) =>
    roles.state === "ready" ? (roles.value.find((one) => one.name === role)?.title ?? role) : role;
  const may = organization.may("manage_access");
  const given = access.load.state === "ready" ? access.load.value : undefined;
  const nobody = given?.length === 0;
  const count =
    opens.load.state === "ready" && !nobody
      ? words.count(opens.load.value.length, opens.more !== undefined)
      : undefined;
  const onlyYou =
    opens.load.state === "ready" &&
    opens.load.value.length === 1 &&
    opens.load.value[0]?.person.id === organization.caller.id;
  /** Whether people and groups are offered before anything is typed, which are still to be read then. */
  const suggests = may && given !== undefined && roles.state === "ready" && (nobody || onlyYou);
  const isRead = [access.load, opens.load, roles].every((one) => one.state !== "loading");
  useEffect(() => {
    if (isRead && !suggests) onHere();
  }, [isRead, suggests, onHere]);

  return (
    <Section
      title={step === undefined ? words.title : `${step}. ${words.title}`}
      aside={count !== undefined && <span className="soft">{count}</span>}
    >
      {nobody ? (
        <div className={may && !calm ? "waiting nobody" : "nobody"}>
          <p>
            <b>{words.nobody.title(title)}</b>
          </p>
          <p>{words.nobody.detail}</p>
        </div>
      ) : (
        <>
          {onlyYou && may && <p>{words.onlyYou}</p>}
          <Loaded of={access.load} what={words.label}>
            {(all) => (
              <Lines label={words.label}>
                {byName(all, nameOf).map((one) => {
                  const { id: grant, person, group, role } = one;
                  const who = nameOf(one);
                  return (
                    <Line
                      key={grant}
                      act={
                        may
                          ? {
                              label: words.take,
                              said: words.takeFrom(
                                role === null ? who : words.whoAs(who, called(role)),
                              ),
                              busyLabel: words.taking,
                              action: async () => {
                                await api.remove("/access/{access}", { access: grant });
                                inLists(
                                  "/access",
                                  (all) => all.filter((one) => one.id !== grant),
                                  {},
                                );
                                readAgain();
                              },
                            }
                          : undefined
                      }
                    >
                      {person !== null && (
                        <Handle kind="person" id={person.id} name={person.name} />
                      )}
                      {group !== null && <Handle kind="group" id={group.id} name={group.title} />}
                      {role !== null && <span className="soft"> {words.as(called(role))}</span>}
                    </Line>
                  );
                })}
              </Lines>
            )}
          </Loaded>
          <More of={access} />
          {/* Who a group stands for, and through what each of them has it. */}
          {access.load.state === "ready" && access.load.value.some((one) => one.group !== null) && (
            <Everyone of={opens} />
          )}
          {lacking !== null && <Unnamed of={lacking} title={title} />}
          {notLookedUp && <p role="status">{words.lacking.notLookedUp}</p>}
        </>
      )}
      {/* Without its roles nobody would be asked for one, and somebody would be let in as nothing. */}
      {may && given !== undefined && (
        <Loaded of={roles} what={words.roles}>
          {(roles) => (
            <LetIn
              app={app}
              roles={roles}
              given={given}
              // Offered before anything is typed only while there is nobody to speak of.
              suggest={nobody || onlyYou}
              onOffered={onHere}
            />
          )}
        </Loaded>
      )}
    </Section>
  );
};

type Given = Answer<"get", "/access">["items"][number];

const nameOf = ({ group, person }: Given): string => group?.title ?? person?.name ?? "";

type Lacking = Answer<"get", "/apps/{app}">["lacking_names"];

/** Who lacks what the app needs, each with the way to where it is written. */
const Unnamed = ({ of, title }: { of: NonNullable<Lacking>; title: string }) => {
  const { show } = useOpen();
  const write = (id: string) => () => {
    toName.add(id);
    show(thingId("person", id));
  };
  const more = of.total - of.people.length;
  return (
    <div role="status">
      <p>
        <b>{words.lacking.title(of.total, title)}</b>
      </p>
      <p>{words.lacking.detail}</p>
      <Lines label={words.lacking.label}>
        {of.people.map((one) => (
          <Line key={one.id}>
            <Name
              kind="person"
              name={one.name ?? ""}
              thing={thingId("person", one.id)}
              onOpen={write(one.id)}
            />
          </Line>
        ))}
      </Lines>
      {more > 0 && <p className="soft">{words.lacking.more(more)}</p>}
    </div>
  );
};

type Opening = Answer<"get", "/apps/{app}/people">["items"][number];
type Opens = ReadList<Opening>;

/** Everyone who would get in now, as the decision says it, each with why. */
const Everyone = ({ of }: { of: Opens }) => {
  if (of.load.state !== "ready" || of.load.value.length === 0) return null;
  const how = (access: Opening["access"]) => {
    const groups = access.flatMap((one) => (one.group === null ? [] : [one.group.title]));
    return groups.length === 0 ? words.directly : words.through(groups.join(words.and));
  };
  return (
    <details className="quiet-details">
      <summary>{words.all(of.load.value.length, of.more !== undefined)}</summary>
      <Lines label={words.everyone}>
        {byName(of.load.value, (one) => one.person.name).map((one) => (
          <Line key={one.person.id}>
            <Handle kind="person" id={one.person.id} name={one.person.name} />{" "}
            <span className="soft">{how(one.access)}</span>
          </Line>
        ))}
      </Lines>
      <More of={of} />
    </details>
  );
};

/** Finds a person or a group by what is typed, and lets them in with one press. */
const LetIn = ({
  app,
  roles,
  given,
  suggest,
  onOffered,
}: {
  app: string;
  roles: AppRole[];
  given: Given[];
  suggest: boolean;
  onOffered: () => void;
}) => {
  const [chosen, setChosen] = useState<string>();
  // One that was removed meanwhile is no role to let anybody in with.
  const role = roles.find((one) => one.id === chosen);
  const [typed, setTyped] = useState("");
  const [asked, setAsked] = useState("");
  const field = useRef<HTMLDivElement>(null);
  const refused = useRefused(field);
  useEffect(() => {
    const timer = setTimeout(() => setAsked(typed.trim()), PAUSE);
    return () => clearTimeout(timer);
  }, [typed]);
  return (
    <div className="stack-tight" ref={field}>
      <RoleChoice of={roles} value={role?.id} onChange={setChosen} />
      <Field
        name="let-in"
        label={words.find}
        help={words.findHelp}
        value={typed}
        onChange={setTyped}
      />
      {refused.shown}
      {(suggest || typed.trim() !== "") && (
        <Candidates
          app={app}
          role={role}
          // With a role they can be let in who have the app without it, or with another.
          given={given
            .filter((one) => role === undefined || one.role === role.name)
            .map((one) => one.group?.id ?? one.person?.id ?? "")}
          search={typed.trim() === "" ? "" : asked}
          // What they typed to find this one is done with. What they typed since is not.
          onGiven={() => setTyped((now) => (now === typed ? "" : now))}
          attempt={refused.attempt}
          onOffered={onOffered}
        />
      )}
    </div>
  );
};

const Candidates = ({
  app,
  role,
  given,
  search,
  onGiven,
  attempt,
  onOffered,
}: {
  app: string;
  role: AppRole | undefined;
  given: string[];
  search: string;
  onGiven: () => void;
  attempt: ReturnType<typeof useRefused>["attempt"];
  onOffered: () => void;
}) => {
  const api = useApi();
  const { caller } = useOrganization();
  const groups = useRead(
    "/groups",
    {},
    search === "" ? { limit: OFFERED + given.length } : { search, limit: MOST },
  );
  const people = useRead("/people", {}, search === "" ? { limit: 1 } : { search, limit: MOST });
  const isRead = groups.load.state !== "loading" && people.load.state !== "loading";
  useEffect(() => {
    if (isRead) onOffered();
  }, [isRead, onOffered]);

  const give = (to: { group: string } | { person: string }, name: string) => ({
    label: role === undefined ? words.give : words.giveAs(role.title),
    busyLabel: words.giving,
    action: async () => {
      const done = await attempt(
        "group" in to ? to.group : to.person,
        (why) => words.notGiven(name, why),
        () => api.post("/access", {}, { app, ...to, ...(role && { role: role.id }) }),
      );
      if (!done) return;
      onGiven();
      readAgain();
    },
  });

  if (groups.load.state !== "ready" || people.load.state !== "ready") return null;
  const offered = groups.load.value.items
    .filter((group) => !given.includes(group.id))
    .slice(0, search === "" ? OFFERED : MOST);
  const found =
    search === "" ? [] : people.load.value.items.filter((one) => !given.includes(one.id));
  const you = search === "" && !given.includes(caller.id);
  const more = search !== "" && (groups.load.value.next ?? people.load.value.next) !== null;
  if (offered.length === 0 && found.length === 0 && !you) {
    if (search === "") return null;
    const there = groups.load.value.items.length + people.load.value.items.length > 0;
    const already = role === undefined ? words.already : words.alreadyAs(role.title);
    return <p role="status">{there ? already : words.noMatch}</p>;
  }
  return (
    <div role="status">
      <Lines label={words.offered}>
        {you && (
          <Line act={give({ person: caller.id }, caller.name)}>
            <Name kind="person" name={caller.name} /> <span className="soft">{words.me}</span>
          </Line>
        )}
        {offered.map((group) => (
          <Line key={group.id} act={give({ group: group.id }, group.title)}>
            <Name kind="group" name={group.title} />
          </Line>
        ))}
        {found.map((person) => (
          <Line key={person.id} act={give({ person: person.id }, person.name)}>
            <Name kind="person" name={person.name} /> <span className="soft">{person.address}</span>
          </Line>
        ))}
      </Lines>
      {more && <p className="soft">{words.others}</p>}
    </div>
  );
};
