import { theDate } from "../apps/when.ts";
import { CopyButton } from "../kit/CopyButton.tsx";
import { words } from "./Key.words.ts";
import { type KeyMade, type Made, pasteLine } from "./keys.ts";
import "./agents.css";

/** What most need of what was made, which stands first and large: the line that has it all. */
export const firstOf = (of: KeyMade) =>
  of.secret === null
    ? undefined
    : {
        heading: words.paste,
        value: pasteLine(window.location.origin, of.secret),
        what: words.line,
      };

/** What goes with that line. It stands with the key, and goes with it. */
export const Given = ({
  of,
  old,
  count = 0,
}: {
  of: KeyMade;
  /** Of the keys that were to end with the making. */
  old?: Made["old"];
  count?: number;
}) => {
  const server = window.location.origin;
  return (
    <div className="given stack-tight">
      <p className="help">{words.whoami}</p>
      <p>{words.works(theDate(of.expires_at))}</p>
      {old !== undefined && (
        <p role="status">{old === "ended" ? words.ended(count) : words.kept}</p>
      )}
      <details className="other-ways">
        <summary>{words.other}</summary>
        {of.secret !== null && (
          <div>
            <h3>{words.alone}</h3>
            <div className="secret-value">
              <code>{of.secret}</code>
              <CopyButton text={of.secret} what={words.label} />
            </div>
          </div>
        )}
        <div>
          <h3>{words.server}</h3>
          <div className="secret-value">
            <code>{server}</code>
            <CopyButton text={server} what={words.address} />
          </div>
        </div>
        <p>
          {words.api}{" "}
          <a href="/api/openapi.json" target="_blank" rel="noreferrer">
            {words.apiLink}
          </a>
          .
        </p>
      </details>
    </div>
  );
};
