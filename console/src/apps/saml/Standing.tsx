import type { Answer } from "../../api/client.ts";
import { useOrganization } from "../../api/organization.ts";
import { useRead } from "../../api/read.ts";
import { buttonClass } from "../../kit/Button.tsx";
import { Loaded } from "../../kit/Loaded.tsx";
import type { AuditEntry } from "../../log/Sentence.tsx";
import { Explained } from "../Explained.tsx";
import { Stopped } from "../Stopped.tsx";
import { inASentence } from "../when.ts";
import { words } from "./Standing.words.ts";

type AppInFull = Answer<"get", "/apps/{app}">;

/**
 * How signing in goes, as far as it can be known: an app with SAML is sent somebody and never says whether it
 * let them in. Then the way to open it.
 */
export const Standing = ({ app }: { app: AppInFull }) => {
  const { may } = useOrganization();
  // Its own page, or by ours, which sends people there signed in.
  const address =
    app.launch_address ??
    (app.saml_settings === null ? undefined : `${app.saml_settings.id}/open/${app.id}`);
  return (
    <div className="stack-tight">
      {may("read_audit_log") && <Last app={app} />}
      {address !== undefined && app.grants > 0 && (
        <div className="buttons">
          <a className={buttonClass()} href={address} target="_blank" rel="noopener">
            {words.open(app.title)}
          </a>
        </div>
      )}
      {/* Whoever may read the log may try it, with access or without: it lets nobody in and sends nothing. */}
      {may("read_audit_log") && app.saml_settings !== null && (
        <p>
          <a href={`${app.saml_settings.id}/try/${app.id}`} target="_blank" rel="noopener">
            {words.told(app.title)}
          </a>
        </p>
      )}
    </div>
  );
};

type Kind =
  | "app_opened"
  | "app_refused"
  | "saml_name_refused"
  | "saml_answer_too_long"
  | "app_request_refused"
  | "saml_app_key_changed"
  | "saml_key_activated";

/** The last of its kind in the log, of one app or of all, if there is one. Nothing while that is not known. */
const useLast = (app: string | undefined, kind: Kind) => {
  const about = app === undefined ? {} : { about: [app] };
  const { load } = useRead("/audit-log", {}, { ...about, kind, limit: 1 });
  return load.state === "ready" ? (load.value.items[0] ?? null) : undefined;
};

const newer = (one: AuditEntry | null, than: AuditEntry | null): boolean =>
  one !== null && (than === null || Date.parse(one.at) > Date.parse(than.at));

const Last = ({ app }: { app: AppInFull }) => {
  const organization = useOrganization().title;
  const sent = useLast(app.id, "app_opened");
  const theirs = [
    useLast(app.id, "app_refused"),
    useLast(app.id, "saml_name_refused"),
    useLast(app.id, "saml_answer_too_long"),
  ];
  const request = useLast(app.id, "app_request_refused");
  const own = useLast(app.id, "saml_app_key_changed");
  const all = useLast(undefined, "saml_key_activated");
  if (sent === undefined || request === undefined || theirs.includes(undefined)) return null;
  if (own === undefined || all === undefined) return null;
  const refused = theirs.reduce<AuditEntry | null>(
    (last, one) => (newer(one ?? null, last) ? (one ?? null) : last),
    null,
  );
  // Anybody can send a request in the app's name. Once somebody was sent there, that says nothing against it.
  const asked = newer(request, sent) ? request : null;
  const stopped = newer(refused, sent) ? refused : sent === null ? asked : null;
  if (stopped !== null) return <Stop app={app.title} of={stopped} />;
  if (sent === null) return <Says>{words.nobody(app.title, organization)}</Says>;
  // A new one that the apps did not go over to is none of this app's yet.
  const every = all !== null && !("apps_stay" in all.details) ? all : null;
  const changed = newer(every, own) ? every : own;
  if (changed !== null && newer(changed, sent)) {
    return <Says>{words.since(app.title, organization, inASentence(changed.at))}</Says>;
  }
  const when = inASentence(sent.at);
  return (
    <>
      <Says>{words.last(sent.actor.name ?? words.somebody, app.title, organization, when)}</Says>
      <p>{words.onlyIt(app.title)}</p>
      {asked !== null && asked.reference !== null && (
        <Stopped
          key={asked.reference}
          summary={words.asked(inASentence(asked.at))}
          reference={asked.reference}
          onType={toChange}
          onMended={() => {}}
        />
      )}
    </>
  );
};

const Says = ({ bad = false, children }: { bad?: boolean; children: string }) => (
  <p className={bad ? "status-says bad" : "status-says"}>
    <b>{children}</b>
  </p>
);

/** Nobody was sent there since one was stopped here: why, and what mends it. */
const Stop = ({ app, of }: { app: string; of: AuditEntry }) => (
  <>
    <Says bad>{words.stopped(app, inASentence(of.at))}</Says>
    {of.reference !== null && <Why key={of.reference} reference={of.reference} />}
  </>
);

const Why = ({ reference }: { reference: string }) => {
  const { load } = useRead("/explanation", {}, { reference });
  return (
    <Loaded of={load} what={words.why}>
      {(one) => <Explained of={one} onType={toChange} />}
    </Loaded>
  );
};

/** Goes to where the connection is changed. */
const toChange = () => {
  const advanced = document.querySelector<HTMLDetailsElement>("details.advanced");
  if (advanced === null) return;
  advanced.open = true;
  advanced.querySelector<HTMLElement>('[data-add="saml.addresses"]')?.click();
};
