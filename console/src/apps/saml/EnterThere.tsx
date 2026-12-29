import { PutInto, PutNotes } from "../PutInto.tsx";
import type { Told } from "../told.ts";
import { type Note, OurKey } from "./OurKey.tsx";

/**
 * What to put into an app that trusts a certificate, in its words. `notes` are what the API says of the
 * organization's certificate, where this is shown before the app is there.
 */
export const EnterThere = ({ told, notes = [] }: { told: Told; notes?: readonly Note[] }) => (
  <div className="stack-tight">
    <OurKey app={told.title} notes={notes} />
    <PutInto told={told} secret={undefined} />
    <PutNotes told={told} />
  </div>
);
