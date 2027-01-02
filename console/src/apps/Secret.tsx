import { useEffect, useRef, useState } from "react";
import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { type Read, readAgain } from "../api/read.ts";
import { Confirm } from "../kit/Confirm.tsx";
import { SecretOnce } from "../kit/SecretOnce.tsx";
import { moveFocus } from "../lib/focus.ts";
import { ProblemError } from "../lib/problem.ts";
import { heldTo } from "./held-to.ts";
import { keep, lacksIds, saved, unsure, useMade, useOnScreen } from "./made.ts";
import { words } from "./Secret.words.ts";

type AppInFull = Answer<"get", "/apps/{app}">;
type Check = Answer<"get", "/apps/{app}/front-check">;

export type Users =
  | {
      /** Of this organization. */
      n: number;
      more: boolean;
      /** How many other organizations the app is open to. */
      others: number;
    }
  /** Not known yet, or it could not be read: whoever says yes is told so. */
  | "reading"
  | "unread";

/** What is said of who a change takes something from: theirs here, then other organizations'. */
export const whoLoses = (
  users: Users,
  title: string,
  here: ((n: number, more: boolean) => string) | undefined,
): string[] => {
  if (users === "reading") return [words.reading(title)];
  if (users === "unread") return [words.unread(title)];
  return [
    ...(here === undefined || users.n === 0 ? [] : [here(users.n, users.more)]),
    ...(users.others === 0 ? [] : [words.others(users.others)]),
  ];
};

/** A request whose answer is lost may have made a new one that nobody will see, or none. */
const orLost = async <T,>(app: string, what: "secret" | "key", made: Promise<T>): Promise<T> => {
  try {
    return await made;
  } catch (thrown) {
    if (thrown instanceof ProblemError && thrown.problem.code === "unreachable") unsure(app, what);
    throw thrown;
  }
};

/** The way on, for whoever looks at a page and not at a command. */
const inThePage = (thrown: unknown): never => {
  if (thrown instanceof ProblemError && thrown.problem.code === LACKS_IDS) {
    throw new ProblemError({ ...thrown.problem, fix: words.secret.fix });
  }
  throw thrown;
};

const LACKS_IDS = "ids_not_kept";

/** A new client secret, after what that stops is said. */
export const NewSecret = ({
  read,
  app,
  users,
}: {
  read: Read<AppInFull>;
  app: AppInFull;
  users: Users;
}) => {
  const api = useApi();
  const organization = useOrganization();
  if (!organization.may("manage_apps")) return null;
  const text = words.secret;
  return (
    <Confirm
      trigger={words.renew}
      tone="plain"
      title={text.title(app.title)}
      lost={[
        text.old,
        text.stops(app.title),
        ...whoLoses(users, app.title, (n, more) => text.who(n, more, app.title)),
      ]}
      waits={users === "reading"}
      yes={{
        label: text.yes,
        busyLabel: text.busy,
        action: (isKnown) =>
          heldTo(read, async (version) => {
            const path = "/apps/{app}/secret";
            const said = isKnown ? { without_ids: true } : undefined;
            const request = api.post(path, { app: app.id }, undefined, { version }, said);
            const made = await orLost(app.id, "secret", request);
            const { settings, notes } = made.value;
            keep(app.id, "secret", settings?.client_secret ?? null, lacksIds(notes));
            readAgain();
          }).catch(inThePage),
      }}
      unless={{ code: LACKS_IDS, label: text.never, note: text.neverNote }}
      no={text.no}
    />
  );
};

const NewKey = ({
  read,
  app,
  title,
  users,
}: {
  read: Read<Check>;
  app: string;
  title: string;
  users: Users;
}) => {
  const api = useApi();
  const organization = useOrganization();
  if (!organization.may("manage_apps")) return null;
  const text = words.key;
  return (
    <Confirm
      trigger={words.renew}
      tone="plain"
      title={text.title(title)}
      lost={[text.old, text.closed(title), ...whoLoses(users, title, undefined)]}
      waits={users === "reading"}
      yes={{
        label: text.yes,
        busyLabel: text.busy,
        action: () =>
          heldTo(read, async (version) => {
            const path = "/apps/{app}/front-check/proxy-key";
            const request = api.post(path, { app }, undefined, { version });
            const made = await orLost(app, "key", request);
            keep(app, "key", made.value.proxy_key);
            readAgain();
          }),
      }}
      no={text.no}
    />
  );
};

/**
 * The place of a secret: the secret, once, while it is here; after that a row that says what is
 * known of it, with what makes another beside it.
 */
const Place = ({
  app,
  what,
  renew,
  inside,
  holds = inside !== undefined,
}: {
  app: string;
  what: "secret" | "key";
  renew: React.ReactNode;
  /** Where the secret goes, shown around it while it is here and without it afterwards. */
  inside?: ((secret: string | undefined) => React.ReactNode) | undefined;
  /** Whether what is around it shows the secret. If not, the secret stands by itself above it. */
  holds?: boolean | undefined;
}) => {
  const { value, known, warning } = useMade(app, what);
  useOnScreen(app, what, value !== undefined);
  const warns = warning !== undefined && (
    <p>
      <b>{warning.detail}</b> {warning.fix}
    </p>
  );
  const text = words[what];
  // What waits for them now, and without it the row of what they just saved.
  const [kept, setKept] = useState(false);
  const row = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!kept || value !== undefined) return;
    setKept(false);
    moveFocus(document.querySelector<HTMLElement>("a.button-go") ?? row.current);
  }, [kept, value]);
  if (value !== undefined) {
    const onKept = () => {
      setKept(true);
      saved(app, what);
    };
    return (
      <SecretOnce label={text.name} value={value} onKept={onKept} inside={holds}>
        {warns}
        {inside?.(value)}
      </SecretOnce>
    );
  }
  const said = {
    saved: words.saved,
    waiting: words.lost,
    unsure: text.unsure,
    notShown: words.notShown,
  }[known ?? "notShown"];
  return (
    <div ref={row} tabIndex={-1} className="stack-tight">
      {inside?.(undefined)}
      <dl className="values" aria-label={text.label}>
        <div className="value">
          <dt>{text.label}</dt>
          <dd>
            <span>{said}</span>
            {renew}
          </dd>
        </div>
      </dl>
      {warns}
    </div>
  );
};

export const ClientSecret = ({
  inside,
  holds,
  ...props
}: {
  read: Read<AppInFull>;
  app: AppInFull;
  users: Users;
  inside?: ((secret: string | undefined) => React.ReactNode) | undefined;
  holds?: boolean | undefined;
}) => (
  <Place
    app={props.app.id}
    what="secret"
    renew={<NewSecret {...props} />}
    inside={inside}
    holds={holds}
  />
);

export const ProxyKeyPlace = (props: {
  read: Read<Check>;
  app: string;
  title: string;
  users: Users;
}) => <Place app={props.app} what="key" renew={<NewKey {...props} />} />;
