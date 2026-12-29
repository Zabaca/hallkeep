import type { Answer } from "../../api/client.ts";
import { useList } from "../../api/read.ts";
import { Handle } from "../../app/Page.tsx";
import { Loaded } from "../../kit/Loaded.tsx";
import { More } from "../../log/Happened.tsx";
import { words } from "./CalledBefore.words.ts";

type AppInFull = Answer<"get", "/apps/{app}">;

/** Who was given the ID that they had in the app before, and the command that gives one. */
export const CalledBefore = ({ app }: { app: AppInFull }) => {
  const list = useList("/apps/{app}/saml/people", { app: app.id }, {}, 20);
  const command = `hallkeep saml give-id ${app.name} --person ADDRESS --id-there ID`;
  return (
    <details className="connection">
      <summary>{words.title(app.title)}</summary>
      <div className="stack-tight">
        <p>{words.why(app.title)}</p>
        <Loaded of={list.load} what={words.what} empty={{ title: words.nobody }}>
          {(people) => (
            <ul className="called-before" aria-label={words.list}>
              {people.map((one) => (
                <li key={one.person.id}>
                  <Handle kind="person" id={one.person.id} name={one.person.name ?? ""} />{" "}
                  <code>{one.id_there}</code>
                </li>
              ))}
            </ul>
          )}
        </Loaded>
        <More of={list} />
        <p>
          {words.give} <code>{command}</code>
        </p>
        <p className="help">{words.told}</p>
      </div>
    </details>
  );
};
