import { useOrganization } from "../api/organization.ts";
import { useRead } from "../api/read.ts";
import { Page, PageHead } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { Loaded } from "../kit/Loaded.tsx";
import { type Load, ready } from "../lib/load.ts";
import { lastingNow, signInNow } from "./summaries.ts";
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
  /** The configuration file that sets it, once the API says so for each. */
  setBy?: string;
}

export default function Settings() {
  const organization = useOrganization();
  const { open, show } = useOpen();
  const settings = useRead("", {});
  const rules = useRead("/rules", {});
  const mail = useRead("/mail", {});
  // Which files set something here. Which settings, the API does not say.
  const files = useRead("/export", {});

  const all: Load<{ lines: Line[]; count: number }> =
    settings.load.state === "ready" && rules.load.state === "ready" && mail.load.state === "ready"
      ? ready(
          (() => {
            const counts = notUsual({
              rules: rules.load.value,
              audit_kept_days: settings.load.value.audit_kept_days,
              through: mail.load.value.through,
            });
            const host = mail.load.value.server?.host;
            const through = mail.load.value.through;
            const lines: Line[] = [
              {
                id: "setting.signin",
                title: words.groups.signin,
                now: signInNow(rules.load.value),
                unusual: counts.signIn > 0,
              },
              {
                id: "setting.lasting",
                title: words.groups.lasting,
                now: lastingNow(rules.load.value),
                unusual: counts.lasting > 0,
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
              },
              {
                id: "setting.log",
                title: words.groups.log,
                now: words.logNow(settings.load.value.audit_kept_days),
                unusual: counts.log > 0,
              },
              {
                id: "setting.name",
                title: words.groups.name,
                now: `${settings.load.value.title} · ${settings.load.value.name}`,
                unusual: false,
              },
            ];
            const count = counts.signIn + counts.lasting + counts.mail + counts.log;
            return { lines, count };
          })(),
        )
      : settings.load.state === "failed"
        ? settings.load
        : rules.load.state === "failed"
          ? rules.load
          : mail.load.state === "failed"
            ? mail.load
            : { state: "loading" };

  const notes = rules.load.state === "ready" ? rules.load.value.notes : [];
  const managed = files.load.state === "ready" ? files.load.value.files : [];

  return (
    <Page title={words.title}>
      <div className="stack-tight">
        <PageHead
          title={
            all.state === "ready"
              ? all.value.count === 0
                ? words.usual
                : words.unusual(all.value.count)
              : words.title
          }
        />
        {notes.map((note) => (
          <div key={note.code} className="waiting what-is-wrong">
            <p>
              <b>{note.detail}</b>
            </p>
          </div>
        ))}
        {managed.length > 0 && organization.may("change_organization") && (
          <p>{words.file(words.and(managed), managed.length > 1)}</p>
        )}
        <Loaded of={all} what={words.title} rows={5}>
          {({ lines }) => (
            <ul className="ruled settings-list" aria-label={words.title}>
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
                      {line.setBy !== undefined && `. ${words.setBy(line.setBy)}`}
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
