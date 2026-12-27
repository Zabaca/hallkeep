import { theDate } from "../apps/when.ts";
import { CopyButton } from "../kit/CopyButton.tsx";
import { words } from "./Key.words.ts";
import { type KeyMade, pasteLine } from "./keys.ts";
import "./agents.css";

/** What an agent needs besides the key itself. It stands with the key, and goes with it. */
export const Given = ({ of }: { of: KeyMade }) => {
  const server = window.location.origin;
  const line = of.secret === null ? undefined : pasteLine(server, of.secret);
  return (
    <div className="given stack-tight">
      <p>{words.works(theDate(of.expires_at))}</p>
      {line !== undefined && (
        <div>
          <h3>{words.paste}</h3>
          <div className="secret-value">
            <code>{line}</code>
            <CopyButton text={line} what={words.paste} />
          </div>
          <p className="help">{words.whoami}</p>
        </div>
      )}
      <div>
        <h3>{words.server}</h3>
        <div className="secret-value">
          <code>{server}</code>
          <CopyButton text={server} what={words.server} />
        </div>
      </div>
      <p>
        {words.api}{" "}
        <a href="/api/openapi.json" target="_blank" rel="noreferrer">
          {words.apiLink}
        </a>
        .
      </p>
    </div>
  );
};
