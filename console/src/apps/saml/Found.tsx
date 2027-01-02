import { useState } from "react";
import { useApi } from "../../api/organization.ts";
import { ActionButton } from "../../kit/Button.tsx";
import { Field } from "../../kit/Form.tsx";
import { ProblemError, toProblem } from "../../lib/problem.ts";
import { words } from "./Found.words.ts";
import type { Ours } from "./OurSide.tsx";
import { askedOf, mayBeKey, readTheirs, type Theirs } from "./read-theirs.ts";
import { words as theirs } from "./TheirSide.words.ts";
import { isOurs, takesAny } from "./to-send.ts";

/** Reads an app's own metadata, and says in sentences what was found before anything is saved. */
export const Found = ({
  ours,
  fill,
  help = words.help,
}: {
  ours: Omit<Ours, "certificate"> | undefined;
  fill: (said: Theirs) => void;
  help?: string;
}) => {
  const api = useApi();
  const [pasted, setPasted] = useState("");
  const [found, setFound] = useState<{ from: string; said: Theirs } | undefined>(undefined);
  const read = async () => {
    setFound(undefined);
    // What is said of it still goes by what was pasted.
    if (mayBeKey(pasted)) setPasted("");
    const asked = askedOf(pasted);
    if (isOurs("address" in asked ? asked.address : asked.text, ours)) {
      throw new ProblemError({ code: "value_wrong", title: words.ours, detail: "" });
    }
    const said = await readTheirs(api, pasted).catch((thrown) => {
      if (!("address" in asked)) throw thrown;
      // Many show it only to whoever is signed in there, and people can do that where Hallkeep cannot.
      const problem = toProblem(thrown);
      // Of a link that shows a web page, it is said already, and that pasting what it shows is no use.
      if (problem.fix === theirs.openSignedIn) throw thrown;
      throw new ProblemError({ ...problem, fix: words.openIt });
    });
    fill(said);
    setFound({ from: "address" in asked ? asked.address : words.pasted, said });
  };
  return (
    <div className="stack-tight">
      <Field
        name="theirs"
        label={words.field}
        help={help}
        value={pasted}
        onChange={setPasted}
        multiline
        mono
      />
      <ActionButton label={words.read} busyLabel={words.reading} action={read} />
      <div role="status" className="stack-tight found">
        {found !== undefined && <Says {...found} />}
      </div>
    </div>
  );
};

const Says = ({ from, said }: { from: string; said: Theirs }) => (
  <>
    <p>
      <b>{words.from(from)}</b> {words.nothing}
    </p>
    <p>{words.id(said.id)}</p>
    <p>{words.sent(said.addresses.map((one) => one.address))}</p>
    {said.notes.length === 0 && (
      <p>{takesAny(said.name_formats) ? words.anyName : words.naming(said.naming.from)}</p>
    )}
    {said.notes.map((one) => (
      // What to do about it is said in this page's words: the API's are for who writes the request.
      <p key={one.code}>
        {one.detail} {words.instead}
      </p>
    ))}
    {said.signs_requests && <p>{words.signs}</p>}
  </>
);
