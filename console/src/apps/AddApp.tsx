import { AddAny } from "./AddAny.tsx";
import { AddKnown } from "./AddKnown.tsx";
import { ANY, ANY_SAML, Picker } from "./Picker.tsx";
import { AddAnySaml } from "./saml/AddAnySaml.tsx";
import "./apps.css";

// What had been typed when the last choice was made, which is what the app is called when no
// template says. Each choice mounts the page anew, so it is kept here.
let called = "";
const chose = (typed: string) => {
  called = typed;
};

/**
 * Adding an app: the list of those that Hallkeep knows, then the form of the one that was chosen.
 * `id` is what was chosen: nothing yet, any app by one of the two ways, or the name of a template.
 */
export default function AddApp({ id }: { id: string }) {
  if (id === "") return <Picker onChoose={chose} />;
  if (id === ANY) return <AddAny called={called} />;
  if (id === ANY_SAML) return <AddAnySaml called={called} />;
  return <AddKnown name={id} />;
}
