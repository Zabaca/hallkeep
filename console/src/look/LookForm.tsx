import { useState } from "react";
import type { Got } from "../api/client.ts";
import type { Read } from "../api/read.ts";
import { Advanced } from "../kit/Advanced.tsx";
import { Field } from "../kit/Form.tsx";
import { useMedia } from "../lib/use-media.ts";
import { SavingForm } from "../save/SavingForm.tsx";
import { useWasKept } from "../save/use-kept.ts";
import { useSaving } from "../save/use-saving.ts";
import { useFileWord } from "../settings/use-file-word.ts";
import { accentFor } from "../theme/accent.ts";
import { words } from "./Look.words.ts";
import { advancedSet, fieldsOf, type Look, sent, shownAs } from "./look.ts";
import { Picture } from "./Picture.tsx";
import { AppPreview, OrganizationPreview } from "./Preview.tsx";
import type { Shade } from "./shade.ts";
import "./Look.css";

/** What a colour picker shows while no colour is set: Hallkeep's own. */
const OWN = "oklch(0.815 0.125 2)";

/** As a colour picker takes it, or undefined for what cannot be read. */
const hexOf = (colour: string): string | undefined => {
  const accent = accentFor(colour);
  return accent.ok ? accent.properties["--accent"] : undefined;
};

/** Where a look is read and written: the organization's, or one app's. */
export interface At {
  /** What the draft of the form is kept under. */
  name: string;
  read: Read<Look>;
  change: (body: object, version: string) => Promise<Got<Look>>;
  /** Null takes the picture away. */
  picture: (dark: boolean, base64: string | null) => Promise<Got<Look>>;
}

export const LookForm = ({ at, look }: { at: At; look: Look }) => {
  const file = useFileWord();
  const saving = useSaving({
    name: at.name,
    read: at.read,
    value: look,
    fields: fieldsOf,
    send: async (changes, version) => file.heard(await at.change(sent(changes), version)),
  });
  const open = useWasKept(at.name);
  const colour = saving.field("colour");
  /** Of an app: what the organization shows where the app has nothing. */
  const theirs = (part: keyof typeof words.labels) => {
    const shown = look.shown[part];
    return look.app === null || look.set[part] !== null || shown === null
      ? undefined
      : words.theirsIs(shown);
  };
  const help = (part: keyof typeof words.labels) =>
    [words.help[part], theirs(part)].filter(Boolean).join(" ");
  const text = (part: "line" | "help_address" | "terms_address" | "privacy_address") => (
    <Field
      {...saving.field(part)}
      label={words.labels[part]}
      help={help(part)}
      mono={part !== "line"}
    />
  );
  const picture = (dark: boolean) => (
    <Picture dark={dark} look={look} read={at.read} send={(base64) => at.picture(dark, base64)} />
  );

  /** The colour that the view is drawn with while it is not saved. What cannot be read is not tried. */
  const changed = colour.value !== fieldsOf(look).colour;
  const tried = changed ? (colour.value === "" ? "" : hexOf(colour.value)) : undefined;

  // The view starts as this screen is, and what is chosen over it is kept nowhere.
  const screen = useMedia("(prefers-color-scheme: dark)") ? "dark" : "light";
  const [chosen, setShade] = useState<Shade>();
  const shade = chosen ?? screen;
  const view = (onShade?: (shade: Shade) => void) => {
    const drawn = { colour: tried, shade, ...(onShade === undefined ? {} : { onShade }) };
    return look.app === null ? (
      <OrganizationPreview {...drawn} of={words.previewOfApps(shownAs(look))} />
    ) : (
      <AppPreview {...drawn} app={look.app.id} of={words.previewOfApp(shownAs(look))} />
    );
  };

  return (
    <div className="look-box">
      <div className="look">
        <div className="look-form">
          <SavingForm
            saving={saving}
            label={words.form}
            submit={words.save}
            busy={words.busy}
            labels={words.labels}
          >
            {picture(false)}
            <div className="look-colour">
              <div className="look-colour-fields">
                <Field {...colour} label={words.labels.colour} help={help("colour")} mono />
                <label className="look-pick">
                  {words.pick}
                  <input
                    type="color"
                    value={hexOf(colour.value || (look.shown.colour ?? OWN)) ?? hexOf(OWN)}
                    onChange={(event) => colour.onChange(event.target.value)}
                  />
                </label>
              </div>
              {view()}
            </div>
            <Advanced count={5} unusual={advancedSet(look)} open={open}>
              {picture(true)}
              {text("line")}
              {text("help_address")}
              {text("terms_address")}
              {text("privacy_address")}
            </Advanced>
          </SavingForm>
          {file.word !== undefined && <p role="status">{file.word}</p>}
        </div>
        {view(setShade)}
      </div>
    </div>
  );
};
