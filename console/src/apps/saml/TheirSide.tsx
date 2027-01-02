import { useState } from "react";
import { useApi } from "../../api/organization.ts";
import { ActionButton } from "../../kit/Button.tsx";
import { Field } from "../../kit/Form.tsx";
import { mayBeKey, readTheirs } from "./read-theirs.ts";
import { words } from "./TheirSide.words.ts";
import { filledFrom } from "./theirs.ts";

/** Reads what an app says of itself in a file or at a link, into the blanks that ask for it. */
export const TheirSide = ({
  app,
  blanks,
  fill,
}: {
  app: string;
  blanks: readonly string[];
  fill: (values: Record<string, string>) => void;
}) => {
  const api = useApi();
  const [pasted, setPasted] = useState("");
  // What the API says of the file it read, once it has filled in from it.
  const [notes, setNotes] = useState<readonly string[] | undefined>(undefined);
  const read = async () => {
    setNotes(undefined);
    if (mayBeKey(pasted)) setPasted("");
    const said = await readTheirs(api, pasted);
    fill(filledFrom(blanks, said));
    // What to do about it is said in this page's words: the API's are for who writes the request.
    setNotes(said.notes.map((one) => `${one.detail} ${words.instead(app)}`));
  };
  return (
    <details className="quiet-details">
      <summary>{words.summary(app)}</summary>
      <div className="stack-tight">
        <Field
          name="theirs"
          label={words.field}
          help={words.help(app)}
          value={pasted}
          onChange={setPasted}
          multiline
          mono
        />
        <ActionButton label={words.read} busyLabel={words.reading} action={read} />
        <div role="status">
          {notes !== undefined && <p>{words.filled}</p>}
          {notes?.map((one) => (
            <p key={one}>{one}</p>
          ))}
        </div>
      </div>
    </details>
  );
};
