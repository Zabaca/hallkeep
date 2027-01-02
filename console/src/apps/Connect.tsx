import type { Answer } from "../api/client.ts";
import { useOrganization } from "../api/organization.ts";
import type { Read } from "../api/read.ts";
import { Values } from "../kit/Values.tsx";
import { ready } from "../lib/load.ts";
import { oneWord } from "./as-text.ts";
import { words } from "./Connect.words.ts";
import { GiveBack } from "./GiveBack.tsx";
import type { OidcApp } from "./oidc.ts";
import { PutFirst, PutInto, PutNotes } from "./PutInto.tsx";
import { ClientSecret, type Users } from "./Secret.tsx";
import { toldOf } from "./told.ts";

type AppInFull = Answer<"get", "/apps/{app}">;

/** What the app's own settings page asks for, the secret once. */
export const Connect = ({
  read,
  app,
  step,
  users,
}: {
  read: Read<AppInFull>;
  app: OidcApp;
  step?: number | undefined;
  /** How many can open it, for what a new secret would stop. */
  users: Users;
}) => {
  const organization = useOrganization();
  const { settings } = app;
  const exact = (label: string, value: string) => ({ label, value, exact: true });
  const [back] = app.oidc.redirect_addresses;
  const word = back === undefined ? undefined : oneWord(back);
  const command = `hallkeep app add ${app.name} --public --redirect ${word ?? "ADDRESS"}`;
  // What the app's template said, when it was added by one on this visit.
  const told = toldOf(app);
  if (told !== undefined) {
    const put = (secret: string | undefined) => <PutInto told={told} secret={secret} />;
    return (
      <>
        <PutFirst told={told} />
        {app.oidc.public ? (
          put(undefined)
        ) : (
          <ClientSecret
            read={read}
            app={app}
            users={users}
            inside={put}
            // An answer that was lost told the settings without the place of the secret in them.
            holds={told.settings.every((one) => one.parts !== null)}
          />
        )}
        <PutNotes told={told} />
      </>
    );
  }
  return (
    <>
      {step !== undefined && <p>{words.where(app.title)}</p>}
      <Values label={words.client} of={ready([exact(words.client, settings.client_id)])} />
      {app.oidc.public ? <p>{words.none}</p> : <ClientSecret read={read} app={app} users={users} />}
      <div>
        <Values label={words.issuer} of={ready([exact(words.issuer, settings.issuer)])} />
        <p className="help">{words.also}</p>
      </div>
      {app.sign_ins?.ever_worked === false && organization.may("manage_apps") && (
        <GiveBack read={read} app={app} />
      )}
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
        {!app.oidc.public && organization.may("manage_apps") && (
          <div className="stack-tight">
            <p>{words.public}</p>
            <Values label={words.command} of={ready([exact(words.command, command)])} />
            {word === undefined && (
              <p className="help">
                {back === undefined ? words.noRedirect(app.title) : words.typeRedirect(back)}
              </p>
            )}
          </div>
        )}
      </details>
    </>
  );
};
