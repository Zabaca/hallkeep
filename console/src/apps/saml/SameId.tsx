import { Handle } from "../../app/Page.tsx";
import type { FieldOf } from "../../save/use-saving.ts";
import { Choice } from "../Choice.tsx";
import { words } from "./SameId.words.ts";

export interface Same {
  /** What was looked for. */
  id: string;
  apps: readonly { id: string; title: string }[];
}

export type Account = "" | "same" | "another";

/**
 * The app calls itself what another one here does. Whether they are one is for a person to say, and neither
 * answer is the usual one: each wrong one lets somebody in as somebody else, or keeps people out.
 */
export const SameId = ({ same, ...field }: FieldOf<Account> & { same: Same }) => (
  <div className="stack-tight">
    <p>
      {words.others(same.apps.length)}{" "}
      {same.apps.map((app, at) => (
        <span key={app.id}>
          {at > 0 && ", "}
          <Handle kind="app" id={app.id} name={app.title} />
        </span>
      ))}
    </p>
    <Choice<Account>
      {...field}
      name="saml.another_account"
      legend={words.which}
      options={[
        { id: "same", label: words.same },
        { id: "another", label: words.another },
      ]}
      note={field.value === "same" ? words.sameNote : undefined}
    />
  </div>
);
