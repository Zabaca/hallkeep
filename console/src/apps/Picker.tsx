import { useState } from "react";
import { useRead } from "../api/read.ts";
import { thingId } from "../app/areas.ts";
import { Thing } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { Field } from "../kit/Form.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import { Name } from "../kit/Name.tsx";
import { ready } from "../lib/load.ts";
import { words as top } from "./AddApp.words.ts";
import { found } from "./found.ts";
import { words } from "./Picker.words.ts";
import "../kit/RuledList.css";

/** What is chosen when no template is. */
export const ANY = "any";
export const ANY_SAML = "any-saml";

export const Picker = ({ onChoose }: { onChoose: (typed: string) => void }) => {
  const read = useRead("/templates", {});
  const { show } = useOpen();
  const [typed, setTyped] = useState("");
  const choose = (name: string) => {
    onChoose(typed.trim());
    show(thingId("new-app", name));
  };
  const known = read.load.state === "ready" ? read.load.value.items : [];
  const { offered, not } = found(known, typed);
  const searched = typed.trim() !== "";

  return (
    <Thing of={ready(null)} kind={top.kind} title={() => top.title}>
      {() => (
        <div className="stack">
          <search aria-label={words.search}>
            <form
              noValidate
              onSubmit={(event) => {
                event.preventDefault();
                // Nothing happens before it is known what there is, nor on one that cannot be added:
                // why it cannot stands in the list. A name that no template has goes on as any app.
                if (!searched || read.load.state !== "ready") return;
                const [first] = offered;
                if (first !== undefined) choose(first.name);
                else if (not.length === 0) choose(ANY);
              }}
            >
              <Field name="which" label={words.which} value={typed} onChange={setTyped} />
            </form>
          </search>
          <p className="visually-hidden" role="status">
            {searched && read.load.state === "ready"
              ? words.found(offered.length + not.length)
              : ""}
          </p>
          {searched && read.load.state === "ready" && offered.length + not.length === 0 && (
            <p>{words.unknown}</p>
          )}
          <ul className="ruled" aria-label={words.list}>
            <li>
              <button type="button" className="row" onClick={() => choose(ANY)}>
                <span className="row-name">
                  <Name kind="app" name={words.any} />
                </span>
                <span className="row-meta">{words.anyNote}</span>
              </button>
            </li>
            <li>
              <button type="button" className="row" onClick={() => choose(ANY_SAML)}>
                <span className="row-name">
                  <Name kind="app" name={words.anySaml} />
                </span>
                <span className="row-meta">{words.anySamlNote}</span>
              </button>
            </li>
            {offered.map((one) => (
              <li key={one.name}>
                <button type="button" className="row" onClick={() => choose(one.name)}>
                  <span className="row-name">
                    <Name kind="app" name={one.title} />
                  </span>
                  <span className="row-meta">{words.about(one)}</span>
                </button>
              </li>
            ))}
            {not.map((one) => (
              <li key={one.name}>
                <div className="row">
                  <span className="row-name gone">
                    <Name kind="app" name={one.title} />
                  </span>
                  <span className="row-meta">{words.notYet(one.cannot ?? "")}</span>
                </div>
              </li>
            ))}
          </ul>
          <Loaded of={read.load} what={words.known}>
            {() => null}
          </Loaded>
        </div>
      )}
    </Thing>
  );
};
