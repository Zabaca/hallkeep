import { useOrganization } from "../api/organization.ts";
import { useRead } from "../api/read.ts";
import { Page, PageHead } from "../app/Page.tsx";
import { words as certificate } from "../apps/saml/certificate/Certificate.words.ts";
import { certificateNow } from "../apps/saml/certificate/now.ts";
import { useOpen } from "../frame/use-open.ts";
import { Loaded } from "../kit/Loaded.tsx";
import { type Load, ready } from "../lib/load.ts";
import { words as lookWords } from "../look/Look.words.ts";
import { summary } from "../look/look.ts";
import { words as outsideWords } from "../outside/area.words.ts";
import { summary as outsideNow } from "../outside/outside.ts";
import { domainsNow, lastingNow, signInNow } from "./summaries.ts";
import { notUsual } from "./usual.ts";
import { words } from "./words.ts";
import "../kit/RuledList.css";
import "../kit/Waiting.css";
import "./Settings.css";

interface Line {
  id: string;
  title: string;
  now: string;
  unusual: boolean;
  bad?: boolean;
  /** The configuration file that sets it, when one does. */
  setBy: string | null;
}

export default function Settings() {
  const { open, show } = useOpen();
  // A customer's admin has how people sign in here, the domains that bring people in among it, and nothing
  // else of the settings.
  const customer = Boolean(useOrganization().customerOf);
  const title = customer ? words.signIn : words.title;
  const settings = useRead("", {});
  const rules = useRead("/rules", {});
  const mail = useRead("/mail", {});
  const look = useRead("/look", {});
  const outside = useRead("/outside-logins", {});
  const saml = useRead("/saml", {});
  const domains = useRead("/domains", {});
  // The others are shown without it where it does not come.
  const trusted = saml.load.state === "ready" ? certificateNow(saml.load.value) : undefined;

  const all: Load<{ lines: Line[]; count: number }> =
    settings.load.state === "ready" &&
    rules.load.state === "ready" &&
    mail.load.state === "ready" &&
    look.load.state === "ready" &&
    // The others are shown also where the domains do not come: opened, that line says what went wrong.
    domains.load.state !== "loading" &&
    outside.load.state === "ready" &&
    saml.load.state !== "loading"
      ? ready(
          (() => {
            const counts = notUsual({
              rules: rules.load.value,
              audit_kept_days: settings.load.value.audit_kept_days,
              agents_need_approval: settings.load.value.agents_need_approval,
              through: mail.load.value.through,
            });
            const host = mail.load.value.server?.host;
            const through = mail.load.value.through;
            const byRules = rules.load.value.set_by_file;
            const bySettings = settings.load.value.set_by_file;
            const lines: Line[] = [
              {
                id: "setting.signin",
                title: words.groups.signin,
                now: signInNow(rules.load.value),
                unusual: counts.signIn > 0,
                setBy: byRules,
              },
              {
                id: "setting.domains",
                title: words.groups.domains,
                now:
                  domains.load.state === "ready"
                    ? domainsNow(domains.load.value)
                    : words.domainsUnknown,
                unusual: false,
                setBy: null,
              },
              {
                id: "outside-logins",
                title: outsideWords.all,
                now: outsideNow(outside.load.value.logins),
                unusual: false,
                setBy: null,
              },
              {
                id: "setting.lasting",
                title: words.groups.lasting,
                now: lastingNow(rules.load.value),
                unusual: counts.lasting > 0,
                setBy: byRules,
              },
              {
                id: "setting.agents",
                title: words.groups.agents,
                now: words.agentsNow(settings.load.value.agents_need_approval),
                unusual: counts.agents > 0,
                setBy: bySettings,
              },
              {
                id: "setting.mail",
                title: words.groups.mail,
                now:
                  through === "own"
                    ? host === undefined
                      ? words.mailNow.ownUnknown
                      : words.mailNow.own(host)
                    : words.mailNow[through],
                unusual: counts.mail > 0,
                bad: through === "nothing",
                setBy: null,
              },
              ...(trusted === undefined
                ? []
                : [
                    {
                      id: "setting.certificate",
                      title: certificate.title,
                      now: trusted,
                      unusual: false,
                      setBy: null,
                    },
                  ]),
              {
                id: "setting.log",
                title: words.groups.log,
                now: words.logNow(settings.load.value.audit_kept_days),
                unusual: counts.log > 0,
                setBy: bySettings,
              },
              {
                id: "setting.look",
                title: lookWords.title,
                now: summary(look.load.value),
                unusual: false,
                setBy: bySettings,
              },
              {
                id: "setting.name",
                title: words.groups.name,
                now: `${settings.load.value.title} · ${settings.load.value.name}`,
                unusual: false,
                setBy: bySettings,
              },
            ];
            if (!customer) {
              return { lines, count: Object.values(counts).reduce((sum, one) => sum + one, 0) };
            }
            const theirs = ["setting.signin", "setting.domains", "setting.lasting"];
            return {
              lines: lines.filter((line) => theirs.includes(line.id)),
              count: counts.signIn + counts.lasting,
            };
          })(),
        )
      : settings.load.state === "failed"
        ? settings.load
        : rules.load.state === "failed"
          ? rules.load
          : mail.load.state === "failed"
            ? mail.load
            : look.load.state === "failed"
              ? look.load
              : outside.load.state === "failed"
                ? outside.load
                : { state: "loading" };

  const notes = rules.load.state === "ready" ? rules.load.value.notes : [];

  return (
    <Page title={title}>
      <div className="stack-tight">
        <PageHead
          title={
            all.state === "ready"
              ? all.value.count === 0
                ? words.usual
                : words.unusual(all.value.count)
              : title
          }
        />
        {notes.map((note) => (
          <div key={note.code} className="waiting what-is-wrong">
            <p>
              <b>{note.detail}</b>
            </p>
          </div>
        ))}
        <Loaded of={all} what={title} rows={5}>
          {({ lines }) => (
            <ul className="ruled settings-list" aria-label={title}>
              {lines.map((line) => (
                <li key={line.id}>
                  <button
                    type="button"
                    className="row"
                    data-thing={line.id}
                    aria-current={open === line.id || undefined}
                    onClick={() => show(line.id)}
                  >
                    <span className="row-name">{line.title}</span>
                    <span className="row-meta">
                      {line.now}
                      {line.setBy !== null && `. ${words.setBy(line.setBy)}`}
                    </span>
                    {line.unusual && (
                      <span className={line.bad === true ? "state state-bad" : "state"}>
                        {words.marked}
                      </span>
                    )}
                  </button>
                </li>
              ))}
            </ul>
          )}
        </Loaded>
      </div>
    </Page>
  );
}
