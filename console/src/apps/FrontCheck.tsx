import { useEffect, useState } from "react";
import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { type Read, readAgain } from "../api/read.ts";
import { Section } from "../app/Page.tsx";
import { Confirm } from "../kit/Confirm.tsx";
import { CopyButton } from "../kit/CopyButton.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import { SecretOnce } from "../kit/SecretOnce.tsx";
import { Values } from "../kit/Values.tsx";
import { ready } from "../lib/load.ts";
import { Choice } from "./Choice.tsx";
import { Folded } from "./Folded.tsx";
import { words } from "./FrontCheck.words.ts";
import { heldTo } from "./held-to.ts";
import { forget, keep, kept } from "./made.ts";
import { forHost, type ProxyKind, proxies } from "./proxies.ts";

type Check = Answer<"get", "/apps/{app}/front-check">;

const CHOSEN = "hallkeep:proxy";

const chosenBefore = (): ProxyKind => {
  const before = localStorage.getItem(CHOSEN);
  return before !== null && before in proxies ? (before as ProxyKind) : "caddy";
};

/** What the proxy in front of an app is told: its configuration, and its key once. */
export const FrontCheck = ({
  read,
  title,
  step,
  closed,
}: {
  read: Read<Check>;
  title: string;
  step?: number | undefined;
  closed: boolean;
}) => (
  <Section title={step === undefined ? words.title : words.step(step)}>
    <Folded closed={closed}>
      <Loaded of={read.load} what={words.title}>
        {(check) => <Setup read={read} check={check} title={title} />}
      </Loaded>
    </Folded>
  </Section>
);

const Setup = ({ read, check, title }: { read: Read<Check>; check: Check; title: string }) => {
  const api = useApi();
  const organization = useOrganization();
  const app = check.app.id;
  const [proxy, setProxy] = useState(chosenBefore);
  const [file, setFile] = useState<{ of: ProxyKind; text: string | undefined }>();
  const [key, setKey] = useState(() => kept(app, "key"));
  useEffect(() => {
    let wanted = true;
    proxies[proxy].load().then(
      (text) => {
        if (wanted) setFile({ of: proxy, text });
      },
      // Gone after an update of Hallkeep, or nobody answered.
      () => {
        if (wanted) setFile({ of: proxy, text: undefined });
      },
    );
    return () => {
      wanted = false;
    };
  }, [proxy]);
  const got = file?.of === proxy ? file : undefined;
  const text = got?.text === undefined ? undefined : forHost(got.text, check.host);

  return (
    <div className="stack-tight">
      <Choice
        name="proxy"
        legend={words.which}
        options={Object.entries(proxies).map(([id, one]) => ({
          id: id as ProxyKind,
          label: one.title,
        }))}
        value={proxy}
        onChange={(next) => {
          localStorage.setItem(CHOSEN, next);
          setProxy(next);
        }}
        note={words.none}
      />
      {got !== undefined && text === undefined && <p role="status">{words.noFile}</p>}
      {text !== undefined && (
        <figure className="file">
          <figcaption>
            <b>{words.file(proxies[proxy].file)}</b>
            <CopyButton text={text} what={words.copy} />
          </figcaption>
          {/* biome-ignore lint/a11y/noNoninteractiveTabindex: it scrolls, so the keyboard reaches it */}
          <pre className="code" tabIndex={0}>
            {text}
          </pre>
        </figure>
      )}
      <p>{words.change(title)}</p>
      <p>{words.key}</p>
      {key === undefined ? (
        <Values
          label={words.keyName}
          of={ready([{ label: words.keyName, value: null, note: words.kept }])}
        />
      ) : (
        <SecretOnce label={words.keyLabel} value={key} onKept={() => forget(app, "key")} />
      )}
      <p>
        <b>{words.only(title)}</b>
      </p>
      {check.notes
        // The key is spoken of above.
        .filter((note) => !note.code.startsWith("secret_"))
        .map((note) => (
          <p key={note.code}>{note.detail}</p>
        ))}
      {organization.may("manage_apps") && key === undefined && (
        <div>
          <Confirm
            trigger={words.newKey}
            tone="plain"
            title={words.confirm.title(title)}
            lost={[words.confirm.old, words.confirm.closed(title)]}
            yes={{
              label: words.confirm.yes,
              busyLabel: words.confirm.busy,
              action: () =>
                heldTo(read, async (version) => {
                  const path = "/apps/{app}/front-check/proxy-key";
                  const made = await api.post(path, { app }, undefined, { version });
                  keep(app, "key", made.value.proxy_key);
                  setKey(made.value.proxy_key ?? undefined);
                  readAgain();
                }),
            }}
            no={words.confirm.no}
          />
        </div>
      )}
    </div>
  );
};
