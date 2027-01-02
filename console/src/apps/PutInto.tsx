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
      <PutList label={words.list(told.title)} settings={told.settings} secret={secret} />
    </div>
  );
};

/** Each setting with its value to copy. `file` is what one is saved as, for apps that want a file. */
export const PutList = ({
  label,
  settings,
  secret,
}: {
  label: string;
  settings: readonly (Told["settings"][number] & { file?: string })[];
  secret: string | undefined;
}) => (
  <ol className="put" aria-label={label}>
    {settings.map(({ field, parts, secret: holds, optional, note, file }) => {
      const value = standing(parts, secret);
      return (
        <li key={field}>
          <p className="put-field">
            <code>{field}</code>
            {optional && <span className="soft">{words.optional}</span>}
          </p>
          {value === null ? (
            <p className="soft">
              {!holds ? words.notYet : secret === undefined ? words.gone : words.above}
            </p>
          ) : (
            <Value field={field} value={value} />
          )}
          {value !== null && file !== undefined && (
            <p>
              <a href={`data:application/x-pem-file,${encodeURIComponent(value)}`} download={file}>
                {words.file(field)}
              </a>
            </p>
          )}
          {note !== null && <p className="help">{note}</p>}
        </li>
      );
    })}
  </ol>
);

/** Longer than this, or in lines, and it is folded: a certificate would hide the settings around it. */
const FOLDED = 200;

const Value = ({ field, value }: { field: string; value: string }) => (
  <div className="put-value">
    {value.length > FOLDED || value.trimEnd().includes("\n") ? (
      <details className="put-long">
        <summary>{words.show(field)}</summary>
        <code>{value}</code>
      </details>
    ) : (
      <code>
        <Breakable text={value} />
      </code>
    )}
    <CopyButton text={value} what={field} />
  </div>
);

/** What its template says first, such as a warning, which still counts once the app is added. */
export const PutFirst = ({ told }: { told: Told }) =>
  told.first === undefined || told.first.length === 0 ? null : (
    <ul className="before">
      {told.first.map((one) => (
        <li key={one}>{one}</li>
      ))}
    </ul>
  );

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
