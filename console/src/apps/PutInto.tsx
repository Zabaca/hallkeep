import { Breakable } from "../kit/Breakable.tsx";
import { CopyButton } from "../kit/CopyButton.tsx";
import { words } from "./PutInto.words.ts";
import { standing, type Told } from "./told.ts";
import "./PutInto.css";

/** What to put where in an app of a template, in its words and in the order in which it asks. */
export const PutInto = ({ told, secret }: { told: Told; secret: string | undefined }) => {
  const { address } = told.where;
  return (
    <div className="stack-tight">
      <p>
        {told.where.text}{" "}
        {address !== null && (
          <a href={address} target="_blank" rel="noopener">
            {words.open(told.title)}
          </a>
        )}
      </p>
      <ol className="put" aria-label={words.list(told.title)}>
        {told.settings.map(({ field, parts, optional, note }) => {
          const value = standing(parts, secret);
          return (
            <li key={field}>
              <p className="put-field">
                <code>{field}</code>
                {optional && <span className="soft">{words.optional}</span>}
              </p>
              {value === null ? (
                <p className="soft">{secret === undefined ? words.gone : words.above}</p>
              ) : (
                <div className="put-value">
                  <code>
                    <Breakable text={value} />
                  </code>
                  <CopyButton text={value} what={field} />
                </div>
              )}
              {note !== null && <p className="help">{note}</p>}
            </li>
          );
        })}
      </ol>
    </div>
  );
};

/** What else its template says of it, and how far that has been tried. */
export const PutNotes = ({ told }: { told: Told }) => (
  <div className="stack-tight">
    {told.notes.map((note) => (
      <p key={note}>{note}</p>
    ))}
    <p className="help">
      {told.tried ? words.tried(told.title, told.version) : words.read(told.title)}
    </p>
  </div>
);
