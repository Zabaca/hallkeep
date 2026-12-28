import { useState } from "react";
import { useApi } from "../../api/organization.ts";
import { ActionButton } from "../../kit/Button.tsx";
import { Field } from "../../kit/Form.tsx";
import { ProblemError } from "../../lib/problem.ts";
import { words } from "./TheirSide.words.ts";
import { asAsked, filledFrom } from "./theirs.ts";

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
  const [filled, setFilled] = useState(false);
  const read = async () => {
    setFilled(false);
    if (pasted.trim() === "") {
      throw new ProblemError({
        code: "value_missing",
        title: words.nothing,
        detail: "",
      });
    }
    const said = await api.post("/saml/metadata", {}, asAsked(pasted));
    fill(filledFrom(blanks, said.value));
    setFilled(true);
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
        <p role="status">{filled ? words.filled : ""}</p>
      </div>
    </details>
  );
};
