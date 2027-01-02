import { useEffect, useRef, useState } from "react";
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
import { ProblemError } from "../lib/problem.ts";
import { say } from "../lib/say.ts";
import { More } from "../log/Happened.tsx";
import { moment } from "../people/moment.ts";
import { keptDraft } from "../save/kept.ts";
import { SavingForm } from "../save/SavingForm.tsx";
import { useKept } from "../save/use-kept.ts";
import { useSaving } from "../save/use-saving.ts";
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
  const may = useOrganization().may("change_organization");
  return (
    <>
      {settings.notes.map((note) => (
        <p key={note.code}>{note.detail}</p>
      ))}
      <Failed />
      {may && settings.server !== null && <Test />}
      {may ? <Server settings={settings} read={read} /> : <p>{text.cannot}</p>}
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
  const [address, setAddress] = useKept("mail.test");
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

const USUAL_PORTS: Record<string, string> = { tls: "465", starttls: "587", none: "25" };

/**
 * The password is not among them: only that one was typed is kept, so that the form can say so. It is
 * another word after each save, so that one that was typed while a save was under way is not taken for saved.
 */
const fieldsOf = ({ server }: Settings) => ({
  host: server?.host ?? "",
  login: server?.login ?? "",
  password_typed: "",
  sender: server?.sender ?? "",
  sender_name: server?.sender_name ?? "",
  port: server === null ? "" : String(server.port),
  security: (server?.security ?? "tls") as string,
});

/** Where a password would go, and as whom. */
const besideIt = ({ host, login }: ReturnType<typeof fieldsOf>) => JSON.stringify([host, login]);

interface Password {
  value: string;
  /** The version when it was typed, and each that a save of their own has made of it since. */
  on: readonly (string | undefined)[];
  /** `besideIt` when it was typed. */
  beside: string;
  /**
   * Why the field was emptied: somebody else changed something, another host or login was chosen,
   * or a refusal at the field says why.
   */
  gone: "moved" | "elsewhere" | "refused" | undefined;
}

const noPassword = (gone?: Password["gone"]): Password => ({
  value: "",
  on: [],
  beside: "",
  gone,
});

const whyEmpty = (gone: Password["gone"]) =>
  gone === "moved"
    ? text.passwordMoved
    : gone === "elsewhere"
      ? text.passwordElsewhere
      : text.passwordAgain;

/** Three questions, and the rest folded. The password is typed, sent once and kept nowhere. */
const Server = ({ settings, read }: { settings: Settings; read: Read<Settings> }) => {
  const api = useApi();
  const organization = useOrganization();
  // It is for the server and the login that it was typed beside, and goes to no other. And whatever
  // somebody else changed meanwhile, it is typed again.
  const [password, setPassword] = useState(() => noPassword());
  const forget = (gone?: Password["gone"]) => setPassword(noPassword(gone));
  const [isInIt, setIsInIt] = useState(false);
  const saves = useRef(0);
  const saving = useSaving({
    name: "mail",
    read,
    value: settings,
    fields: fieldsOf,
    send: async (changes, version, there) => {
      const { password_typed = "", ...rest } = changes;
      saves.current += 1;
      // What was typed since they pressed is not what they pressed for.
      const forgetSent = (gone?: Password["gone"]) =>
        setPassword((now) => (now === password ? noPassword(gone) : now));
      // Only what was changed, so that nothing set through the API is written over.
      const body: Record<string, unknown> = { ...rest };
      const all = { ...fieldsOf(there), ...changes };
      if (password_typed !== "") {
        const title =
          password.value === ""
            ? whyEmpty(password.gone)
            : !password.on.includes(version)
              ? text.passwordMoved
              : password.beside !== besideIt(all)
                ? text.passwordElsewhere
                : undefined;
        if (title !== undefined) {
          forgetSent("refused");
          throw new ProblemError({ code: "value_missing", title, detail: "", field: "password" });
        }
        body["password"] = password.value;
      }
      if (there.server === null) {
        body["host"] = all.host;
        body["sender"] = all.sender;
      }
      if (body["login"] === "") body["login"] = null;
      if ("port" in body) {
        // An emptied one is the usual one, as the help says, and the API takes no empty one.
        const port = all.port === "" ? (USUAL_PORTS[all.security] ?? "") : all.port;
        // What is no number is sent as it is, for the API to say what it takes.
        body["port"] = /^\d+$/.test(port) ? Number(port) : port;
      }
      const sent = body as Body<"patch", "/mail">;
      const got = await api.patch("/mail", {}, sent, { version });
      forgetSent();
      // Only one that was typed beside what was saved here, and not beside something older.
      setPassword((now) =>
        now.on.includes(version) ? { ...now, on: [...now.on, got.version] } : now,
      );
      return got;
    },
  });
  // Folded away, what was filled in there would seem to be gone after signing in.
  const [open] = useState(() =>
    ["port", "security"].some((field) => field in keptDraft(organization, "mail")),
  );

  const { values } = saving;
  // At once, or what is typed next would be added to it and take it along. Not under their hands: the rest
  // of it would stay, and be taken for the whole. It goes as they leave it, and Save does not take it.
  const isMoved = password.value !== "" && !password.on.includes(read.version);
  if (password.value !== "") {
    if (isMoved) {
      if (!isInIt) forget("moved");
    } else if (password.beside !== besideIt(values)) forget("elsewhere");
  }
  const mark = saving.field("password_typed");
  const security = saving.field("security");
  const unusual = [
    values.security !== "tls",
    values.port !== "" && values.port !== USUAL_PORTS[values.security],
  ].filter(Boolean).length;
  const help = isMoved
    ? text.passwordMoved
    : values.password_typed !== "" && password.value === "" && password.gone !== "refused"
      ? whyEmpty(password.gone)
      : settings.server?.login == null
        ? text.passwordNew
        : text.passwordKept;
  // It can change under somebody who types, who does not hear a help text change.
  useEffect(() => void (help === text.passwordMoved && say(help)), [help]);

  return (
    <>
      <Section title={settings.server === null ? text.adding : text.form}>
        <SavingForm
          saving={{
            ...saving,
            undo: () => {
              saving.undo();
              forget();
            },
            take: (name) => {
              saving.take(name);
              if (password.value !== "") forget("moved");
            },
          }}
          label={text.form}
          submit={text.save}
          busy={text.busy}
          labels={{
            host: text.host,
            login: text.login,
            password_typed: text.password,
            sender: text.sender,
            sender_name: text.senderName,
            port: text.port,
            security: text.security,
          }}
          advanced={
            <Advanced count={2} unusual={unusual} open={open}>
              <div className="field">
                <label htmlFor="mail-security">{text.security}</label>
                <select
                  id="mail-security"
                  name="security"
                  className="input"
                  value={security.value}
                  onChange={(event) => security.onChange(event.target.value)}
                >
                  {["tls", "starttls", "none"].map((one) => (
                    <option key={one} value={one}>
                      {text.securities[one]}
                    </option>
                  ))}
                </select>
              </div>
              <Field {...saving.field("port")} label={text.port} help={text.portHelp} />
            </Advanced>
          }
        >
          <Field {...saving.field("host")} label={text.host} help={text.hostHelp} mono />
          <Field {...saving.field("login")} label={text.login} help={text.loginHelp} mono />
          {/* biome-ignore lint/a11y/noStaticElementInteractions: the focus of the field inside */}
          <div onFocus={() => setIsInIt(true)} onBlur={() => setIsInIt(false)}>
            <Field
              name="password"
              type="password"
              label={text.password}
              help={help}
              value={password.value}
              onChange={(value) => {
                // What is added to one goes nowhere that this one does not.
                const { on, beside } =
                  password.value === ""
                    ? { on: [read.version], beside: besideIt(values) }
                    : password;
                setPassword({ value, on, beside, gone: undefined });
                mark.onChange(value === "" ? "" : `typed ${saves.current}`);
              }}
              autoComplete="new-password"
            />
          </div>
          <Field {...saving.field("sender")} type="email" label={text.sender} />
          <Field {...saving.field("sender_name")} label={text.senderName} />
          {values.host !== (settings.server?.host ?? "") && values.host !== "" && (
            <div className="effect" role="status">
              <h3>{words.does}</h3>
              <p>{text.effect(values.host)}</p>
            </div>
          )}
        </SavingForm>
      </Section>
      {settings.server !== null && (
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
                // What was filled in was about the server that is gone.
                saving.undo();
                forget();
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
