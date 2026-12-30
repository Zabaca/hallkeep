import { PutList } from "../apps/PutInto.tsx";
import type { Login } from "./outside.ts";
import { words } from "./Saml.words.ts";

const setting = (field: string, value: string, note: string | null = null) => ({
  field,
  parts: [value],
  secret: false,
  optional: false,
  note,
});

/** What the other server has to know of us, for this login alone. */
export const Ours = ({ login }: { login: Login }) => {
  if (login.saml === null) return null;
  const id = login.saml.our_id;
  return (
    <div className="stack-tight">
      <p>{words.ours.where}</p>
      <PutList
        label={words.ours.list}
        settings={[setting(words.ours.metadata, id)]}
        secret={undefined}
      />
      <details className="quiet-details">
        <summary>{words.ours.each}</summary>
        <PutList
          label={words.ours.eachList}
          settings={[
            setting(words.ours.id, id, words.ours.idNote),
            setting(words.ours.answers, login.return_address, words.ours.answersNote),
          ]}
          secret={undefined}
        />
      </details>
      <p>{words.ours.stays}</p>
    </div>
  );
};
