import { useList } from "../api/read.ts";
import { Section, Thing } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { Button } from "../kit/Button.tsx";
import { ready } from "../lib/load.ts";
import { Happened } from "../log/Happened.tsx";
import { words } from "./Reference.words.ts";

/** What went wrong for someone who quotes the number that they were shown. */
export default function Reference({ id }: { id: string }) {
  const log = useList("/audit-log", {}, { reference: id });
  const { show } = useOpen();
  // A sign-in to an app that did not go through has an explanation, with what mends it.
  const stopped =
    log.load.state === "ready" &&
    log.load.value.some((one) => ["app_refused", "app_request_refused"].includes(one.kind));
  return (
    <Thing of={ready(id)} kind={words.kind} title={() => id} under={() => words.under}>
      {() => (
        <>
          {stopped && (
            <div className="buttons">
              <Button tone="main" onClick={() => show(`why.${id}`)}>
                {words.why}
              </Button>
            </div>
          )}
          <Section title={words.what}>
            <Happened of={log} none={words.none} />
          </Section>
        </>
      )}
    </Thing>
  );
}
