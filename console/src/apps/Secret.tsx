import { useEffect, useRef, useState } from "react";
import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { type Read, readAgain } from "../api/read.ts";
import { Confirm } from "../kit/Confirm.tsx";
import { SecretOnce } from "../kit/SecretOnce.tsx";
import { ProblemError } from "../lib/problem.ts";
import { heldTo } from "./held-to.ts";
import { keep, saved, unsure, useMade } from "./made.ts";
import { words } from "./Secret.words.ts";

type AppInFull = Answer<"get", "/apps/{app}">;
type Check = Answer<"get", "/apps/{app}/front-check">;

export interface Users {
  /** Of this organization. */
  n: number;
  more: boolean;
  /** How many other organizations the app is open to. */
  others: number;
}

/** A request whose answer is lost may have made a new one that nobody will see, or none. */
const orLost = async <T,>(app: string, what: "secret" | "key", made: Promise<T>): Promise<T> => {
  try {
    return await made;
  } catch (thrown) {
    if (thrown instanceof ProblemError && thrown.problem.code === "unreachable") unsure(app, what);
    throw thrown;
  }
};

/** A new client secret, after what that stops is said. */
export const NewSecret = ({
  read,
  app,
  users,
}: {
  read: Read<AppInFull>;
  app: AppInFull;
  users: Users | undefined;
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
        ...(users === undefined || users.n === 0 ? [] : [text.who(users.n, users.more, app.title)]),
        ...(users === undefined || users.others === 0 ? [] : [words.others(users.others)]),
      ]}
      yes={{
        label: text.yes,
        busyLabel: text.busy,
        action: () =>
          heldTo(read, async (version) => {
            const path = "/apps/{app}/secret";
            const request = api.post(path, { app: app.id }, undefined, { version });
            const made = await orLost(app.id, "secret", request);
            keep(app.id, "secret", made.value.settings.client_secret);
            readAgain();
          }),
      }}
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
  users: Users | undefined;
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
      lost={[
        text.old,
        text.closed(title),
        ...(users === undefined || users.others === 0 ? [] : [words.others(users.others)]),
      ]}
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
}: {
  app: string;
  what: "secret" | "key";
  renew: React.ReactNode;
}) => {
  const { value, known } = useMade(app, what);
  const text = words[what];
  // What waits for them now, and without it the row of what they just saved.
  const [kept, setKept] = useState(false);
  const row = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!kept || value !== undefined) return;
    setKept(false);
    (document.querySelector<HTMLElement>("a.button-go") ?? row.current)?.focus();
  }, [kept, value]);
  if (value !== undefined) {
    const onKept = () => {
      setKept(true);
      saved(app, what);
    };
    return <SecretOnce label={text.name} value={value} onKept={onKept} />;
  }
  const said = {
    saved: words.saved,
    waiting: words.lost,
    unsure: text.unsure,
    notShown: words.notShown,
  }[known ?? "notShown"];
  return (
    <div ref={row} tabIndex={-1}>
      <dl className="values" aria-label={text.label}>
        <div className="value">
          <dt>{text.label}</dt>
          <dd>
            <span>{said}</span>
            {renew}
          </dd>
        </div>
      </dl>
    </div>
  );
};

export const ClientSecret = (props: {
  read: Read<AppInFull>;
  app: AppInFull;
  users: Users | undefined;
}) => <Place app={props.app.id} what="secret" renew={<NewSecret {...props} />} />;

export const ProxyKeyPlace = (props: {
  read: Read<Check>;
  app: string;
  title: string;
  users: Users | undefined;
}) => <Place app={props.app} what="key" renew={<NewKey {...props} />} />;
