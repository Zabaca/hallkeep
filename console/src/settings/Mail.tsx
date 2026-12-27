import { useState } from "react";
import type { Answer, Body } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { type Read, readAgain, useList, useRead } from "../api/read.ts";
import type { components } from "../api/schema.ts";
import { thingId } from "../app/areas.ts";
import { Lines } from "../app/Lines.tsx";
import { Section, Thing } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { Advanced } from "../kit/Advanced.tsx";
import { Confirm } from "../kit/Confirm.tsx";
import { Field, Form } from "../kit/Form.tsx";
import { ProblemView } from "../kit/ProblemView.tsx";
import { More } from "../log/Happened.tsx";
import { moment } from "../people/moment.ts";
import { words as text } from "./Mail.words.ts";
import { words } from "./words.ts";

type Settings = Answer<"get", "/mail">;
type Tested = Answer<"post", "/mail/test">;

const now = (it: Settings) =>
  it.through === "own"
    ? it.server === null
      ? words.mailNow.ownUnknown
      : words.mailNow.own(it.server.host)
    : words.mailNow[it.through];

export const Mail = () => {
  const mail = useRead("/mail", {});
  return (
    <Thing of={mail.load} kind={words.title} title={() => words.groups.mail} under={now}>
      {(it) => <Inside settings={it} read={mail} />}
    </Thing>
  );
};

const Inside = ({ settings, read }: { settings: Settings; read: Read<Settings> }) => {
  const api = useApi();
  const organization = useOrganization();
  const may = organization.may("change_organization");
  return (
    <>
      {settings.notes.map((note) => (
        <p key={note.code}>{note.detail}</p>
      ))}
      <Failed />
      {may && settings.server !== null && <Test />}
      {may ? (
        // Fresh fields for each version, so that nothing typed rests on an older one.
        <Server key={settings.version} settings={settings} read={read} />
      ) : (
        <p>{text.cannot}</p>
      )}
      {may && settings.server !== null && (
        <div className="buttons">
          <Confirm
            trigger={text.remove.trigger}
            title={text.remove.title}
            lost={[...text.remove.lost]}
            yes={{
              label: text.remove.yes,
              busyLabel: text.remove.busy,
              action: async () => {
                await api.remove("/mail", {}, { version: read.version });
                readAgain();
              },
            }}
            no={text.remove.no}
          />
        </div>
      )}
    </>
  );
};

/** The letters of invitations that did not go, with what the mail server said. */
const Failed = () => {
  const { show } = useOpen();
  const letters = useList("/mail/failed-letters", {});
  if (letters.load.state === "failed") return <ProblemView problem={letters.load.problem} />;
  if (letters.load.state !== "ready") return null;
  const failed = letters.load.value;
  return (
    <Section title={text.failed.title}>
      {failed.length === 0 ? (
        <p className="soft">{text.failed.none}</p>
      ) : (
        <div className="letters">
          <Lines label={text.failed.title}>
            {failed.map((one) => (
              <li key={one.id}>
                <span className="theirs">
                  <bdi>{text.failed.to(one.address)}</bdi>{" "}
                  <span className="soft">
                    {text.failed.written(moment(one.written_at))} {one.why} {next(one)}
                  </span>
                </span>
                <button
                  type="button"
                  className="link-button"
                  aria-label={text.failed.openTo(one.address)}
                  onClick={() => show(thingId("invitation", one.invitation))}
                >
                  {text.failed.open}
                </button>
              </li>
            ))}
          </Lines>
        </div>
      )}
      <More of={letters} />
    </Section>
  );
};

/** What becomes of a letter that failed. */
const next = (one: components["schemas"]["FailedLetter"]): string => {
  if (one.given_up_at !== null) return text.failed.givenUp(moment(one.given_up_at));
  if (!one.is_tried_again) return "";
  return one.again_at === null ? text.failed.waits : text.failed.again(moment(one.again_at));
};

const Test = () => {
  const api = useApi();
  const [address, setAddress] = useState("");
  const [tested, setTested] = useState<Tested & { address: string }>();
  return (
    <Section title={text.test.title}>
      <Form
        label={text.test.title}
        tone="plain"
        submit={{
          label: text.test.send,
          busyLabel: text.test.sending,
          action: async () => {
            setTested(undefined);
            const to = address.trim();
            const { value } = await api.post("/mail/test", {}, { address: to });
            setTested({ ...value, address: to });
          },
        }}
      >
        <Field
          name="address"
          type="email"
          label={text.test.address}
          help={text.test.addressHelp}
          value={address}
          onChange={setAddress}
        />
      </Form>
      {tested !== undefined && (
        <div role="status">
          {tested.sent ? (
            <p>{text.test.took(tested.address)}</p>
          ) : (
            <>
              <p className="bad">{text.test.not}</p>
              <p>{tested.reason?.detail}</p>
              <p>{tested.reason?.fix}</p>
            </>
          )}
        </div>
      )}
    </Section>
  );
};

/** Three questions, and the rest folded. The password is typed, sent once and kept nowhere. */
const Server = ({ settings, read }: { settings: Settings; read: Read<Settings> }) => {
  const api = useApi();
  const was = {
    host: settings.server?.host ?? "",
    login: settings.server?.login ?? "",
    sender: settings.server?.sender ?? "",
    sender_name: settings.server?.sender_name ?? "",
    port: settings.server === null ? "" : String(settings.server.port),
    security: settings.server?.security ?? "tls",
  };
  const [typed, setTyped] = useState(was);
  const [password, setPassword] = useState("");
  const set = (name: keyof typeof was) => (value: string) =>
    setTyped((all) => ({ ...all, [name]: value }));

  const usualPort = typed.security === "starttls" ? "587" : "465";
  const unusual = [typed.security !== "tls", typed.port !== "" && typed.port !== usualPort].filter(
    Boolean,
  ).length;
  const changed = Object.entries(typed).filter(
    ([name, value]) => value !== was[name as keyof typeof was],
  );

  const save = async () => {
    // Only what was changed, so that nothing set through the API is written over.
    const body: Record<string, unknown> = Object.fromEntries(changed);
    if (settings.server === null) {
      body["host"] = typed.host;
      body["sender"] = typed.sender;
    }
    if ("login" in body && typed.login === "") body["login"] = null;
    if ("port" in body) {
      if (typed.port === "") delete body["port"];
      else body["port"] = Number(typed.port);
    }
    if (password !== "") body["password"] = password;
    await api.patch("/mail", {}, body as Body<"patch", "/mail">, { version: read.version });
    setPassword("");
    readAgain();
  };

  return (
    <Section title={settings.server === null ? text.adding : text.form}>
      <Form
        label={text.form}
        submit={{ label: text.save, busyLabel: text.busy, action: save }}
        unsaved={changed.length > 0 || password !== ""}
        advanced={
          <Advanced count={2} unusual={unusual}>
            <div className="field">
              <label htmlFor="mail-security">{text.security}</label>
              <select
                id="mail-security"
                name="security"
                className="input"
                value={typed.security}
                onChange={(event) => set("security")(event.target.value)}
              >
                {["tls", "starttls", "none"].map((one) => (
                  <option key={one} value={one}>
                    {text.securities[one]}
                  </option>
                ))}
              </select>
            </div>
            <Field
              name="port"
              label={text.port}
              help={text.portHelp}
              value={typed.port}
              onChange={set("port")}
            />
          </Advanced>
        }
      >
        <Field
          name="host"
          label={text.host}
          help={text.hostHelp}
          value={typed.host}
          onChange={set("host")}
          mono
        />
        <Field
          name="login"
          label={text.login}
          help={text.loginHelp}
          value={typed.login}
          onChange={set("login")}
          mono
        />
        <Field
          name="password"
          type="password"
          label={text.password}
          help={settings.server?.login == null ? text.passwordNew : text.passwordKept}
          value={password}
          onChange={setPassword}
          autoComplete="new-password"
        />
        <Field
          name="sender"
          type="email"
          label={text.sender}
          value={typed.sender}
          onChange={set("sender")}
        />
        <Field
          name="sender_name"
          label={text.senderName}
          value={typed.sender_name}
          onChange={set("sender_name")}
        />
        {typed.host !== was.host && typed.host !== "" && (
          <div className="effect" role="status">
            <h3>{words.does}</h3>
            <p>{text.effect(typed.host)}</p>
          </div>
        )}
      </Form>
    </Section>
  );
};
