import { useLayoutEffect } from "react";
import { useOrganization } from "../api/organization.ts";
import { useList } from "../api/read.ts";
import { addressIn, areas } from "../app/areas.ts";
import { Page } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { dayName } from "../lib/time.ts";
import { Happened } from "../log/Happened.tsx";
import type { AuditEntry } from "../log/Sentence.tsx";
import { words } from "./Home.words.ts";
import "./Home.css";

const PAGE = 50;

const titleOf = (entries: readonly AuditEntry[], more: boolean): string => {
  const now = new Date();
  const today = dayName(now, now);
  const count = entries.filter((one) => dayName(new Date(one.at), now) === today).length;
  return words.today(count, more && count === entries.length);
};

/**
 * What waits for a yes, and what happened. What waits comes with ticket 17: it stands under the title,
 * which then says how much does.
 */
export default function Home() {
  const organization = useOrganization();
  const log = useList("/audit-log", {}, {}, PAGE);
  const { open } = useOpen();
  const jobs = areas
    .flatMap((area) => area.jobs ?? [])
    .filter((job) => organization.may(job.needs));
  const { load } = log;
  // Once something is open beside it, what happened is the list that it was chosen from.
  const list = open !== undefined;
  // What is chosen next is read from its top.
  // biome-ignore lint/correctness/useExhaustiveDependencies: run for each thing that is opened
  useLayoutEffect(() => {
    document.querySelector(".leaf-thing")?.scrollTo(0, 0);
  }, [open]);
  return (
    <Page
      title={words.title}
      other={
        list ? undefined : (
          <div className="stack-tight">
            <h2>{words.happened}</h2>
            <Happened of={log} />
          </div>
        )
      }
    >
      <h1>{load.state === "ready" ? titleOf(load.value, log.more !== undefined) : words.plain}</h1>
      {list ? (
        <div className="home-list">
          <Happened of={log} />
        </div>
      ) : (
        jobs.length > 0 && (
          <ul className="jobs" aria-label={words.jobs}>
            {jobs.map((job) => (
              <li key={job.to}>
                <a href={addressIn(organization.name, job.to)}>{job.title}</a>
              </li>
            ))}
          </ul>
        )
      )}
    </Page>
  );
}
