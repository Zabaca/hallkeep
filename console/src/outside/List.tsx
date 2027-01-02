import { useOrganization } from "../api/organization.ts";
import { useRead } from "../api/read.ts";
import { thingId } from "../app/areas.ts";
import { Thing } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { Button } from "../kit/Button.tsx";
import { words as settings } from "../settings/words.ts";
import { words as area } from "./area.words.ts";
import { words } from "./Outside.words.ts";
import { type Login, stageOf, titlesOn } from "./outside.ts";
import { words as saml } from "./Saml.words.ts";
import "../kit/RuledList.css";

/** The organization's outside logins, and the way to another. */
export default function OutsideLogins() {
  const read = useRead("/outside-logins", {});
  return (
    <Thing
      of={read.load}
      kind={settings.title}
      title={({ logins }) => {
        const on = titlesOn(logins);
        return on === "" ? words.list.none : words.list.on(on);
      }}
    >
      {({ logins }) => <List logins={logins} />}
    </Thing>
  );
}

const List = ({ logins }: { logins: readonly Login[] }) => {
  const { show } = useOpen();
  const may = useOrganization().may("change_organization");
  const add = (kind: "google" | "github" | "open_id" | "saml") => () =>
    show(thingId("new-outside", kind));
  return (
    <div className="stack">
      <p>{words.list.what}</p>
      {logins.length > 0 && (
        <ul className="ruled" aria-label={area.all}>
          {logins.map((login) => (
            <li key={login.id}>
              <button
                type="button"
                className="row"
                onClick={() => show(thingId("outside", login.id))}
              >
                <span className="row-name">{login.title}</span>
                <span className="row-meta">{words.names[login.kind]}</span>
                <span className="state">{words.state[stageOf(login)]}</span>
              </button>
            </li>
          ))}
        </ul>
      )}
      {logins.length > 0 && titlesOn(logins) === "" && <p>{words.list.noneOn}</p>}
      {may ? (
        <div className="stack-tight">
          <div className="buttons">
            <Button onClick={add("google")}>{words.list.add(words.names.google)}</Button>
            <Button onClick={add("github")}>{words.list.add(words.names.github)}</Button>
          </div>
          <details>
            <summary>{words.list.more}</summary>
            <div className="buttons">
              <Button onClick={add("open_id")}>{words.list.openId}</Button>
              <Button onClick={add("saml")}>{saml.list}</Button>
            </div>
          </details>
        </div>
      ) : (
        <p className="soft">{words.list.cannot}</p>
      )}
    </div>
  );
};
