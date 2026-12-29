import { useRead } from "../../api/read.ts";
import { Loaded } from "../../kit/Loaded.tsx";
import { PutList } from "../PutInto.tsx";
import { type Note, OurKey } from "./OurKey.tsx";
import { words } from "./OurSide.words.ts";

/** Our own values, for an app of which nobody knows what it calls them. */
export interface Ours {
  id: string;
  metadata_address: string;
  sign_in_address: string;
  /** None as long as there is no certificate, or none that opens. */
  certificate: string | null;
}

const setting = (field: string, value: string | null, note: string | null = null) => ({
  field,
  parts: value === null ? null : [value],
  secret: false,
  optional: false,
  note,
});

/** What to put into any app, most of which need no more than the first line. `app` is what it is called, if that is known. */
export const OurValues = ({ app, ours }: { app: string; ours: Ours }) => (
  <div className="stack-tight">
    <p>{words.where}</p>
    <PutList
      label={words.list(app)}
      settings={[setting(words.metadata, ours.metadata_address, words.metadataNote)]}
      secret={undefined}
    />
    <details className="quiet-details">
      <summary>{words.each}</summary>
      <PutList
        label={words.eachList(app)}
        settings={[
          setting(words.id, ours.id),
          setting(words.signIn, ours.sign_in_address),
          { ...setting(words.certificate, ours.certificate), file: words.file },
        ]}
        secret={undefined}
      />
    </details>
  </div>
);

/** Those of the organization, before any app has them. */
export const OurSide = ({ app }: { app: string }) => {
  const read = useRead("/saml", {});
  return (
    <Loaded of={read.load} what={words.what}>
      {(login) => {
        const [active] = login.keys;
        const two: Note[] =
          login.keys.length > 1 ? [{ code: "saml_two_keys", detail: "", fix: "" }] : [];
        const ends = login.notes.find((one) => one.code === "saml_certificate_ends");
        return (
          <div className="stack-tight">
            <OurKey app={app} notes={[...login.notes, ...two]} />
            {ends !== undefined && <p>{ends.detail}</p>}
            <OurValues
              app={app}
              ours={{ ...login, certificate: active?.certificate?.pem ?? null }}
            />
          </div>
        );
      }}
    </Loaded>
  );
};
