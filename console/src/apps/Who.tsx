import { useEffect, useState } from "react";
import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { type ReadList, readAgain, useInLists, useList, useRead } from "../api/read.ts";
import { thingId } from "../app/areas.ts";
import { Line, Lines } from "../app/Lines.tsx";
import { Handle, Section } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { Field } from "../kit/Form.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import { Name } from "../kit/Name.tsx";
import { ProblemView } from "../kit/ProblemView.tsx";
import { byName } from "../lib/by-name.ts";
import { type Problem, toProblem } from "../lib/problem.ts";
import { More } from "../log/Happened.tsx";
import { toName } from "../people/to-name.ts";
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
}: {
  app: string;
  title: string;
  /** Who of those who may lacks a first or a last name, where the app needs them. */
  lacking: Lacking;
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
  const may = organization.may("manage_access");
  const nobody = access.load.state === "ready" && access.load.value.length === 0;
  const count =
    opens.load.state === "ready" && !nobody
      ? words.count(opens.load.value.length, opens.more !== undefined)
      : undefined;
  const onlyYou =
    opens.load.state === "ready" &&
    opens.load.value.length === 1 &&
    opens.load.value[0]?.person.id === organization.caller.id;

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
                {byName(all, (one) => one.group?.title ?? one.person?.name ?? "").map(
                  ({ id: grant, person, group, role }) => (
                    <Line
                      key={grant}
                      act={
                        may
                          ? {
                              label: words.take,
                              said: words.takeFrom(person?.name ?? group?.title ?? ""),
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
                      {role !== null && <span className="soft"> {words.as(role)}</span>}
                    </Line>
                  ),
                )}
              </Lines>
            )}
          </Loaded>
          <More of={access} />
          {/* Who a group stands for, and through what each of them has it. */}
          {access.load.state === "ready" && access.load.value.some((one) => one.group !== null) && (
            <Everyone of={opens} />
          )}
          {lacking !== null && <Unnamed of={lacking} title={title} />}
        </>
      )}
      {may && access.load.state === "ready" && (
        <LetIn
          app={app}
          given={access.load.value.map((one) => one.group?.id ?? one.person?.id ?? "")}
          // Offered before anything is typed only while there is nobody to speak of.
          suggest={nobody || onlyYou}
        />
      )}
    </Section>
  );
};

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
const LetIn = ({ app, given, suggest }: { app: string; given: string[]; suggest: boolean }) => {
  const [typed, setTyped] = useState("");
  // Told here and not at their line, which goes with the next letter that is typed.
  const [refused, setRefused] = useState<Problem>();
  const [asked, setAsked] = useState("");
  useEffect(() => {
    const timer = setTimeout(() => setAsked(typed.trim()), PAUSE);
    return () => clearTimeout(timer);
  }, [typed]);
  return (
    <div className="stack-tight">
      <Field
        name="let-in"
        label={words.find}
        help={words.findHelp}
        value={typed}
        onChange={setTyped}
      />
      {refused !== undefined && <ProblemView problem={refused} />}
      {(suggest || typed.trim() !== "") && (
        <Candidates
          app={app}
          given={given}
          search={typed.trim() === "" ? "" : asked}
          // What they typed to find this one is done with. What they typed since is not.
          onGiven={() => setTyped((now) => (now === typed ? "" : now))}
          onTry={() => setRefused(undefined)}
          onRefused={setRefused}
        />
      )}
    </div>
  );
};

const Candidates = ({
  app,
  given,
  search,
  onGiven,
  onTry,
  onRefused,
}: {
  app: string;
  given: string[];
  search: string;
  onGiven: () => void;
  onTry: () => void;
  onRefused: (problem: Problem) => void;
}) => {
  const api = useApi();
  const { caller } = useOrganization();
  const groups = useRead(
    "/groups",
    {},
    search === "" ? { limit: OFFERED + given.length } : { search, limit: MOST },
  );
  const people = useRead("/people", {}, search === "" ? { limit: 1 } : { search, limit: MOST });

  const give = (to: { group: string } | { person: string }, name: string) => ({
    label: words.give,
    busyLabel: words.giving,
    action: async () => {
      onTry();
      try {
        await api.post("/access", {}, { app, ...to });
      } catch (thrown) {
        const problem = toProblem(thrown);
        onRefused({ ...problem, title: words.notGiven(name, problem.title) });
        return;
      }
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
    return <p role="status">{there ? words.already : words.noMatch}</p>;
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
