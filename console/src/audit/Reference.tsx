import { useList } from "../api/read.ts";
import { Section, Thing } from "../app/Page.tsx";
import { ready } from "../lib/load.ts";
import { Happened } from "../log/Happened.tsx";
import { words } from "./Reference.words.ts";

/** What went wrong for someone who quotes the number that they were shown. */
export default function Reference({ id }: { id: string }) {
  const log = useList("/audit-log", {}, { reference: id });
  return (
    <Thing of={ready(id)} kind={words.kind} title={() => id} under={() => words.under}>
      {() => (
        <Section title={words.what}>
          <Happened of={log} none={words.none} />
        </Section>
      )}
    </Thing>
  );
}
