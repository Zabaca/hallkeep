import { useRef, useState } from "react";
import type { Answer } from "../api/client.ts";
import { useApi } from "../api/organization.ts";
import { type Read, readAgain } from "../api/read.ts";
import { asAsked } from "../apps/saml/theirs.ts";
import { theDate } from "../apps/when.ts";
import { ActionButton } from "../kit/Button.tsx";
import { Field } from "../kit/Form.tsx";
import { moveFocus } from "../lib/focus.ts";
import { atField, ProblemError, toProblem } from "../lib/problem.ts";
import { say } from "../lib/say.ts";
import type { Login } from "./outside.ts";
import { words as saml } from "./Saml.words.ts";
import { type Change, theirs } from "./saml.ts";

const words = saml.theirs;

type Said = Answer<"post", "/outside-logins/metadata">;

const wrong = (title: string) => new ProblemError({ code: "value_missing", title, detail: "" });

/**
 * What Hallkeep has to know of the other server: read from its metadata, or typed. What was read stands there in
 * sentences before anything is saved, since whoever wrote that file says where people type their password.
 */
export const Theirs = ({ login, read }: { login: Login; read: Read<Login> }) => {
  const api = useApi();
  const box = useRef<HTMLDivElement>(null);
  const [pasted, setPasted] = useState("");
  const [found, setFound] = useState<{ from: string; said: Said } | undefined>(undefined);
  const [issuer, setIssuer] = useState("");
  const [signIn, setSignIn] = useState(login.saml?.sign_in_address ?? "");
  const [certificate, setCertificate] = useState("");
  const kept = login.saml?.certificates.map((one) => one.fingerprint) ?? [];
  const save = async (change: Change) => {
    // The form goes with what was missing, so the focus goes to the top of what then stands here.
    const thing = box.current?.closest<HTMLElement>(".leaf-thing");
    const at = { outside_login: login.id };
    const sent = api.patch("/outside-logins/{outside_login}", at, change, {
      version: read.version,
    });
    await sent.catch(async (thrown) => {
      if (toProblem(thrown).code === "version_old") await readAgain();
      throw thrown;
    });
    say(words.saved);
    await readAgain();
    moveFocus(thing);
  };
  const readIt = async () => {
    setFound(undefined);
    if (pasted.trim() === "") throw wrong(words.nothing);
    const asked = asAsked(pasted);
    const got = await api.post("/outside-logins/metadata", {}, asked).catch((thrown) => {
      // What is wrong with what was pasted is said, and not only that something is.
      const problem = toProblem(thrown);
      throw new ProblemError(atField(problem, "text") ?? atField(problem, "address") ?? problem);
    });
    const said = got.value;
    if (login.issuer !== null && said.issuer !== login.issuer) {
      throw new ProblemError({
        code: "value_wrong",
        title: words.another(said.issuer),
        detail: "",
      });
    }
    setFound({ from: "address" in asked ? asked.address : words.pasted, said });
  };
  const typed = async () => {
    const all = certificate.trim() === "" ? kept : [...kept, certificate];
    const given = { issuer: login.issuer ?? issuer, signIn, certificates: all };
    if (given.issuer.trim() === "" || given.signIn.trim() === "" || all.length === 0) {
      throw wrong(words.all);
    }
    await save(theirs(login, given));
  };
  return (
    <div className="stack" ref={box}>
      <div className="stack-tight">
        <Field
          name="metadata"
          label={words.metadata}
          help={words.metadataHelp}
          value={pasted}
          onChange={(value) => {
            setPasted(value);
            setFound(undefined);
          }}
          multiline
          mono
        />
        <ActionButton label={words.read} busyLabel={words.reading} action={readIt} />
        <div role="status" className="stack-tight">
          {found !== undefined && (
            <>
              <p>
                <b>{words.from(found.from)}</b> {words.calls(found.said.issuer)}{" "}
                {words.at(found.said.sign_in_address)}
              </p>
              <p>{words.look(found.said.sign_in_host)}</p>
              <p>{words.signs(found.said.certificates.map((one) => theDate(one.ends_at)))}</p>
            </>
          )}
        </div>
        {found !== undefined && (
          <ActionButton
            tone="main"
            label={words.save}
            busyLabel={words.saving}
            action={() =>
              save(
                theirs(login, {
                  issuer: found.said.issuer,
                  signIn: found.said.sign_in_address,
                  certificates: found.said.certificates.map((one) => one.pem),
                }),
              )
            }
          />
        )}
      </div>
      <details>
        <summary>{words.byHand}</summary>
        <div className="stack-tight">
          {login.issuer === null && (
            <Field
              name="issuer"
              label={words.issuer}
              help={words.issuerHelp}
              value={issuer}
              onChange={setIssuer}
              mono
            />
          )}
          <Field
            name="saml.sign_in_address"
            label={words.signIn}
            help={words.signInHelp}
            value={signIn}
            onChange={setSignIn}
            type="url"
          />
          <Field
            name="saml.certificates"
            label={words.certificate}
            help={words.certificateHelp}
            value={certificate}
            onChange={setCertificate}
            multiline
            mono
          />
          <ActionButton label={words.save} busyLabel={words.saving} action={typed} />
        </div>
      </details>
    </div>
  );
};
