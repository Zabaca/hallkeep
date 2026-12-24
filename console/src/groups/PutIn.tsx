import { useEffect, useState } from "react";
import { useApi } from "../api/organization.ts";
import { readAgain, useRead } from "../api/read.ts";
import { Line, Lines } from "../app/Lines.tsx";
import { Field } from "../kit/Form.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import { Name } from "../kit/Name.tsx";
import { words } from "./groups.words.ts";

const text = words.members;
const PAUSE = 200;
const MOST = 6;

/** Finds someone among all the people by what is typed, and puts them in with one press. */
export const PutIn = ({ group }: { group: string }) => {
  const [typed, setTyped] = useState("");
  const [asked, setAsked] = useState("");
  useEffect(() => {
    const timer = setTimeout(() => setAsked(typed.trim()), PAUSE);
    return () => clearTimeout(timer);
  }, [typed]);
  return (
    <div className="stack-tight">
      <Field
        name="person"
        label={text.find}
        help={text.findHelp}
        value={typed}
        onChange={setTyped}
      />
      {asked !== "" && typed.trim() !== "" && <Candidates group={group} search={asked} />}
    </div>
  );
};

const Candidates = ({ group, search }: { group: string; search: string }) => {
  const api = useApi();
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
                const there = person.groups.some((one) => one.id === group);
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
                              await api.post("/groups/{group}/members", { group }, body);
                              await readAgain();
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
