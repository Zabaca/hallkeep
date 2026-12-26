import { useState } from "react";
import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { type Read, readAgain } from "../api/read.ts";
import { Section } from "../app/Page.tsx";
import { Confirm } from "../kit/Confirm.tsx";
import { SecretOnce } from "../kit/SecretOnce.tsx";
import { Values } from "../kit/Values.tsx";
import { ready } from "../lib/load.ts";
import { words } from "./Connect.words.ts";
import { Folded } from "./Folded.tsx";
import { heldTo } from "./held-to.ts";
import { forget, keep, kept } from "./made.ts";

type AppInFull = Answer<"get", "/apps/{app}">;

/** What the app's own settings page asks for, the secret once. */
export const Connect = ({
  read,
  app,
  step,
  users,
  closed,
}: {
  read: Read<AppInFull>;
  app: AppInFull;
  step?: number | undefined;
  /** How many can open it, for what a new secret would stop. */
  users: { n: number; more: boolean } | undefined;
  /** Whether the app has what it needs, so the values are there only for who asks. */
  closed: boolean;
}) => {
  const api = useApi();
  const organization = useOrganization();
  const { settings } = app;
  const [secret, setSecret] = useState(() => kept(app.id, "secret"));
  const exact = (label: string, value: string) => ({ label, value, exact: true });
  return (
    <Section title={step === undefined ? words.title(app.title) : words.step(step, app.title)}>
      <Folded closed={closed}>
        {step !== undefined && <p>{words.where(app.title)}</p>}
        <Values label={words.client} of={ready([exact(words.client, settings.client_id)])} />
        {app.oidc.public ? (
          <p>{words.none}</p>
        ) : secret === undefined ? (
          <Values
            label={words.secret}
            of={ready([{ label: words.secret, value: null, note: words.kept }])}
          />
        ) : (
          <SecretOnce
            label={words.secretLabel}
            value={secret}
            onKept={() => forget(app.id, "secret")}
          />
        )}
        <div>
          <Values label={words.issuer} of={ready([exact(words.issuer, settings.issuer)])} />
          <p className="help">{words.also}</p>
        </div>
        <details className="quiet-details">
          <summary>{words.more}</summary>
          <Values
            label={words.moreLabel}
            of={ready([
              exact(words.discovery, settings.discovery_address),
              exact(words.authorization, settings.authorization_address),
              exact(words.token, settings.token_address),
              exact(words.userinfo, settings.userinfo_address),
              exact(words.keys, settings.keys_address),
              exact(words.signOut, settings.sign_out_address),
              exact(words.scopes, settings.scopes.join(" ")),
            ])}
          />
        </details>
        {organization.may("manage_apps") && !app.oidc.public && secret === undefined && (
          <div>
            <Confirm
              trigger={words.lost}
              tone="plain"
              title={words.confirm.title(app.title)}
              lost={[
                words.confirm.old,
                words.confirm.stops(app.title),
                ...(users === undefined || users.n === 0
                  ? []
                  : [words.confirm.who(users.n, users.more, app.title)]),
              ]}
              yes={{
                label: words.confirm.yes,
                busyLabel: words.confirm.busy,
                action: () =>
                  heldTo(read, async (version) => {
                    const path = "/apps/{app}/secret";
                    const made = await api.post(path, { app: app.id }, undefined, { version });
                    const value = made.value.settings.client_secret;
                    keep(app.id, "secret", value);
                    setSecret(value ?? undefined);
                    readAgain();
                  }),
              }}
              no={words.confirm.no}
            />
          </div>
        )}
      </Folded>
    </Section>
  );
};
