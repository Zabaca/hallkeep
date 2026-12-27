import { useRead } from "../api/read.ts";
import { Handle, Thing } from "../app/Page.tsx";
import { words } from "./area.words.ts";
import { Explained } from "./Explained.tsx";

/** What stopped the sign-in of somebody who was shown this reference. */
export default function Why({ id }: { id: string }) {
  const explanation = useRead("/explanation", {}, { reference: id });
  return (
    <Thing of={explanation.load} kind={words.why} title={() => id}>
      {(it) => (
        <>
          {it.app !== null && (
            <p>
              <Handle kind="app" id={it.app.id} name={it.app.title} />
            </p>
          )}
          <Explained of={it} secretHere />
        </>
      )}
    </Thing>
  );
}
