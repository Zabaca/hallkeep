import { useEffect, useState } from "react";
import type { Answer } from "../api/client.ts";
import type { Read } from "../api/read.ts";
import { CopyButton } from "../kit/CopyButton.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import { Choice } from "./Choice.tsx";
import { words } from "./FrontCheck.words.ts";
import { useMade } from "./made.ts";
import { forHost, type ProxyKind, proxies } from "./proxies.ts";
import { ProxyKeyPlace, type Users } from "./Secret.tsx";

type Check = Answer<"get", "/apps/{app}/front-check">;

const CHOSEN = "hallkeep:proxy";

const chosenBefore = (): ProxyKind => {
  const before = localStorage.getItem(CHOSEN);
  return before !== null && before in proxies ? (before as ProxyKind) : "caddy";
};

/**
 * What the proxy in front of an app is told: its configuration, and its key once. A new key is
 * shown whether or not the rest has been read.
 */
export const FrontCheck = ({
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
  const check = read.load.state === "ready" ? read.load.value : undefined;
  // Once it was shown its place stays, with the focus that "I have saved it" leaves there.
  const isNew = useMade(app, "key").value !== undefined;
  const [hadKey, setHadKey] = useState(isNew);
  if (isNew && !hadKey) setHadKey(true);
  return (
    <div className="stack-tight">
      {check === undefined ? (
        <Loaded of={read.load} what={words.title}>
          {() => null}
        </Loaded>
      ) : (
        <File check={check} title={title} />
      )}
      {(check !== undefined || hadKey) && (
        <ProxyKeyPlace read={read} app={app} title={title} users={users} />
      )}
      {check !== undefined && <Notes check={check} title={title} />}
    </div>
  );
};

const Notes = ({ check, title }: { check: Check; title: string }) => (
  <>
    <p>
      <b>{words.only(title)}</b>
    </p>
    {check.notes
      // The key is spoken of above.
      .filter((note) => !note.code.startsWith("secret_"))
      .map((note) => (
        <p key={note.code}>{note.detail}</p>
      ))}
  </>
);

const File = ({ check, title }: { check: Check; title: string }) => {
  const [proxy, setProxy] = useState(chosenBefore);
  const [file, setFile] = useState<{ of: ProxyKind; text: string | undefined }>();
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
    <>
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
    </>
  );
};
