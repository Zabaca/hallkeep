import { useEffect, useRef, useState } from "react";
import type { Answer } from "../api/client.ts";
import { useApi } from "../api/organization.ts";
import { readAgain, useInLists, useRead } from "../api/read.ts";
import { Line, Lines } from "../app/Lines.tsx";
import { useRefused } from "../app/Refused.tsx";
import { Field } from "../kit/Form.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import { Name } from "../kit/Name.tsx";
import { words } from "./groups.words.ts";

const text = words.members;
const PAUSE = 200;
const MOST = 6;

type Of = Answer<"get", "/groups/{group}">;

/** Finds someone among all the people by what is typed, and puts them in with one press. */
export const PutIn = ({ group }: { group: Of }) => {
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
      <Field
        name="person"
        label={text.find}
        help={text.findHelp}
        value={typed}
        onChange={setTyped}
      />
      {refused.shown}
      {asked !== "" && typed.trim() !== "" && (
        <Candidates group={group} search={asked} attempt={refused.attempt} />
      )}
    </div>
  );
};

const Candidates = ({
  group,
  search,
  attempt,
}: {
  group: Of;
  search: string;
  attempt: ReturnType<typeof useRefused>["attempt"];
}) => {
  const api = useApi();
  const inLists = useInLists();
  const { load } = useRead("/people", {}, { search, limit: MOST });
  return (
    <Loaded of={load} what={text.found} rows={1}>
      {({ items, next }) => (
        <div role="status">
          {items.length === 0 ? (
            <p>{text.nobody}</p>
          ) : (
            <Lines label={text.found}>
              {items.map((person) => {
                const there = person.groups.some((one) => one.id === group.id);
                return (
                  <Line
                    key={person.id}
                    act={
                      there
                        ? undefined
                        : {
                            label: text.put,
                            busyLabel: text.putting,
                            action: async () => {
                              const body = { person: person.id };
                              const done = await attempt(
                                person.id,
                                (why) => text.notPut(person.name, why),
                                () =>
                                  api.post("/groups/{group}/members", { group: group.id }, body),
                              );
                              if (!done) return;
                              const { id, name, title } = group;
                              inLists("/groups/{group}/members", (all) => [...all, person], {
                                group: id,
                              });
                              inLists("/people", (all) =>
                                all.map((one) =>
                                  one.id === person.id
                                    ? { ...one, groups: [...one.groups, { id, name, title }] }
                                    : one,
                                ),
                              );
                              readAgain();
                            },
                          }
                    }
                  >
                    <Name kind="person" name={person.name} />{" "}
                    <span className="soft">{there ? text.already : person.address}</span>
                  </Line>
                );
              })}
            </Lines>
          )}
          {next !== null && <p className="soft">{text.others}</p>}
        </div>
      )}
    </Loaded>
  );
};
