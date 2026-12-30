import type { Answer } from "../api/client.ts";
import { useOrganization } from "../api/organization.ts";
import { type Read, type ReadList, useList, useRead } from "../api/read.ts";
import { addressIn, areas } from "../app/areas.ts";
import { ListHeading, Page } from "../app/Page.tsx";
import { words as certificate } from "../apps/saml/certificate/Certificate.words.ts";
import { type Login, type Owed, owedOf } from "../apps/saml/certificate/keys.ts";
import { theDate } from "../apps/when.ts";
import { useOpen } from "../frame/use-open.ts";
import { buttonClass } from "../kit/Button.tsx";
import { dayName } from "../lib/time.ts";
import { Happened } from "../log/Happened.tsx";
import type { AuditEntry } from "../log/Sentence.tsx";
import { Accounts } from "./Accounts.tsx";
import { type Approval, answers } from "./AgentAsk.tsx";
import { type AccessRequest, Asked, othersOf } from "./Asked.tsx";
import { words } from "./Home.words.ts";
import { type Dates, Leaving } from "./Leaving.tsx";
import "./Home.css";

const PAGE = 50;

const titleOf = (entries: readonly AuditEntry[], more: boolean): string => {
  const now = new Date();
  const today = dayName(now, now);
  const count = entries.filter((one) => dayName(new Date(one.at), now) === today).length;
  return words.today(count, more && count === entries.length);
};

/** What waits for a yes, and what happened. */
export default function Home() {
  const { may } = useOrganization();
  if (may("manage_access")) return <WhoeverAnswers />;
  return may("read") ? <WhoeverReads /> : <Shown />;
}

const useWaiting = () => useList("/approvals", {}, { waiting: true });

type ToSeeTo = Answer<"get", "/provisioning">;
type NotCome = Answer<"get", "/not-come/counts">;
const useNotCome = () => useRead("/not-come/counts", {});

const WhoeverAnswers = () => (
  <Shown
    asked={useList("/access-requests", {})}
    agents={useWaiting()}
    dates={useRead("/leaving", {})}
    saml={useRead("/saml", {})}
    notCome={useNotCome()}
    accounts={useRead("/provisioning", {})}
  />
);
/** Whoever reads a date in the API reads it here, also one that is held. */
const WhoeverReads = () => (
  <Shown
    agents={useWaiting()}
    dates={useRead("/leaving", {})}
    saml={useRead("/saml", {})}
    notCome={useNotCome()}
  />
);

/** What waits stands under the title, which then says how much does. */
const Shown = ({
  asked,
  agents,
  dates,
  saml,
  notCome,
  accounts,
}: {
  asked?: ReadList<AccessRequest>;
  agents?: ReadList<Approval>;
  dates?: Dates;
  saml?: Read<Login>;
  notCome?: Read<NotCome>;
  accounts?: Read<ToSeeTo>;
}) => {
  const organization = useOrganization();
  const log = useList("/audit-log", {}, {}, PAGE);
  const { open } = useOpen();
  const jobs = areas
    .flatMap((area) => area.jobs ?? [])
    .filter((job) => organization.may(job.needs));
  const { load } = log;
  // Once something is open beside it, what happened is the list that it was chosen from.
  const list = open !== undefined;
  // Only what the reader may answer waits for them.
  const waits =
    (asked?.load.state === "ready"
      ? othersOf(asked.load.value, organization.caller.id).length
      : 0) +
    (agents?.load.state === "ready"
      ? agents.load.value.filter((one) => answers(organization.role, one)).length
      : 0);
  const unread = asked?.more !== undefined || agents?.more !== undefined;
  const happened =
    load.state === "ready" ? titleOf(load.value, log.more !== undefined) : words.plain;
  // What stands over the links grows when it is read: a title of two lines on a phone, and who waits.
  // A link that moves under a finger is not pressed, so none is offered before then.
  const reads = [asked, agents, dates, saml, notCome, accounts];
  const settled = [load, ...reads.map((one) => one?.load)].every((one) => one?.state !== "loading");
  const brought = notCome?.load.state === "ready" ? notCome.load.value : undefined;
  const { unverified } = organization;
  const onePasskey = organization.onePasskey && organization.role === "owner";
  const trusted =
    organization.may("manage_apps") && saml?.load.state === "ready"
      ? owedOf(saml.load.value)
      : undefined;
  const write = brought?.is_due === true && organization.may("start_recovery");
  // What is theirs to do stands under the title, which then says so and not what happened.
  // Said once it stands there, which is when the links may be pressed.
  const theirs = [trusted !== undefined, unverified, onePasskey, write];
  const apps = accounts?.load.state === "ready" ? accounts.load.value.apps : [];
  const owed = list || !settled ? 0 : theirs.filter(Boolean).length + apps.length;
  return (
    <Page
      title={words.title}
      // Below the links on a phone, so it waits as they do.
      other={
        list || !settled ? undefined : (
          <div className="stack-tight">
            <h2>{words.happened}</h2>
            <Happened of={log} />
          </div>
        )
      }
    >
      <ListHeading aria-live="polite">
        {waits > 0 ? words.waiting(waits, unread) : owed > 0 ? words.toDo(owed) : happened}
      </ListHeading>
      <Asked of={asked} agents={agents} />
      {list ? (
        <div className="home-list">
          <Happened of={log} />
        </div>
      ) : settled ? (
        <>
          {trusted !== undefined && <Trusted of={trusted} organization={organization.name} />}
          {unverified && (
            <div className="home-owed stack-tight">
              <p>{words.unverified}</p>
              <div className="buttons">
                {/* A page of the server's, where the address is shown to be theirs. */}
                <a className={buttonClass("go")} href="/ways-in">
                  {words.verify}
                </a>
              </div>
            </div>
          )}
          {onePasskey && (
            <div className="home-owed stack-tight">
              <p>{words.onePasskey}</p>
              <p>
                <a href="/ways-in">{words.addWay}</a>
              </p>
            </div>
          )}
          {accounts !== undefined &&
            apps.map((app) => <Accounts key={app.app.id} app={app} fresh={accounts.fresh} />)}
          {dates !== undefined && <Leaving of={dates} />}
          {brought?.is_due === true && (
            <div className="home-owed stack-tight">
              <p>{words.notCome(brought.people, brought.first_password_ends_at)}</p>
              <p>
                <a href={addressIn(organization.name, "people?open=not-come")}>
                  {write ? words.writeToThem : words.seeNotCome}
                </a>
              </p>
            </div>
          )}
          {jobs.length > 0 && (
            <ul className="jobs" aria-label={words.jobs}>
              {jobs.map((job) => (
                <li key={job.to}>
                  <a href={addressIn(organization.name, job.to)}>{job.title}</a>
                </li>
              ))}
            </ul>
          )}
        </>
      ) : null}
    </Page>
  );
};

/** What is to be done about the certificate that apps trust. */
const Trusted = ({ of, organization }: { of: Owed; organization: string }) => (
  <div className="home-owed stack-tight">
    <p>
      {of.what === "ends"
        ? certificate.owed.ends(theDate(of.at), of.over, of.apps)
        : of.what === "left"
          ? certificate.owed.left(of.apps)
          : certificate.owed.closed(of.apps)}
    </p>
    <p>
      <a href={addressIn(organization, "settings?open=setting.certificate")}>
        {certificate.owed.look}
      </a>
    </p>
  </div>
);
