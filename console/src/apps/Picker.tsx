import { useEffect, useRef, useState } from "react";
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
  // Enter before the list has come is kept, and done when it is here.
  const [pressed, setPressed] = useState(false);
  // Nothing on one that cannot be added: why it cannot stands in the list. A name that no template has
  // goes on as any app.
  const go = () => {
    const [first] = offered;
    if (first !== undefined) choose(first.name);
    else if (not.length === 0) choose(ANY);
  };
  const goOn = useRef(go);
  goOn.current = go;
  const { state } = read.load;
  useEffect(() => {
    if (!pressed || state === "loading") return;
    setPressed(false);
    if (state === "ready") goOn.current();
  }, [pressed, state]);

  return (
    <Thing of={ready(null)} kind={top.kind} title={() => top.title}>
      {() => (
        <div className="stack">
          <search aria-label={words.search}>
            <form
              noValidate
              onSubmit={(event) => {
                event.preventDefault();
                if (!searched) return;
                if (state === "loading") setPressed(true);
                else if (state === "ready") go();
              }}
            >
              <Field
                name="which"
                label={words.which}
                value={typed}
                onChange={(to) => {
                  setTyped(to);
                  // It was said of what stood there then.
                  setPressed(false);
                }}
              />
            </form>
          </search>
          <p className={pressed ? "soft" : "visually-hidden"} role="status">
            {pressed
              ? words.coming
              : searched && state === "ready"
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
