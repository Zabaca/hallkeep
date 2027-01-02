import { useRef, useState } from "react";
import type { Answer } from "../api/client.ts";
import { useApi } from "../api/organization.ts";
import { type Read, readAgain, useRead } from "../api/read.ts";
import { ActionButton } from "../kit/Button.tsx";
import { Field } from "../kit/Form.tsx";
import { moveFocus } from "../lib/focus.ts";
import { atField, ProblemError, toProblem } from "../lib/problem.ts";
import { say } from "../lib/say.ts";
import { type Login, sameServer } from "./outside.ts";
import { certificateIn, mayBeKey, metadataIn, typedIn } from "./pasted.ts";
import { words as saml } from "./Saml.words.ts";
import { type Change, lastDay, theirs } from "./saml.ts";

const words = saml.theirs;

type Said = Answer<"post", "/outside-logins/metadata">;

const wrong = (title: string) => new ProblemError({ code: "value_missing", title, detail: "" });

/**
 * What Hallkeep has to know of the other server: read from its metadata, or typed. What was read stands there in
 * sentences before anything is saved, since whoever wrote that file says where people type their password.
 */
export const Theirs = ({
  login,
  read,
  onMeanwhile,
}: {
  login: Login;
  read: Read<Login>;
  /** Whether somebody else saved it first. This form goes then, and says nothing any more. */
  onMeanwhile: (was: boolean) => void;
}) => {
  const api = useApi();
  const box = useRef<HTMLDivElement>(null);
  const [pasted, setPasted] = useState("");
  const [found, setFound] = useState<{ from: string; said: Said } | undefined>(undefined);
  const [issuer, setIssuer] = useState("");
  const [signIn, setSignIn] = useState(login.saml?.sign_in_address ?? "");
  const [certificate, setCertificate] = useState("");
  const kept = login.saml?.certificates.map((one) => one.fingerprint) ?? [];
  const all = useRead("/outside-logins", {});
  const logins = all.load.state === "ready" ? all.load.value.logins : [];
  const same = sameServer(login, logins, login.issuer ?? found?.said.issuer ?? issuer);
  // One whose key others may have is not taken again, and does not keep the others out.
  const certificates = found?.said.certificates.filter((one) => !one.key_may_be_known) ?? [];
  const out = found?.said.certificates.filter((one) => one.key_may_be_known) ?? [];
  const save = async (change: Change) => {
    // The form goes with what was missing, so the focus goes to the top of what then stands here.
    const thing = box.current?.closest<HTMLElement>(".leaf-thing");
    const at = { outside_login: login.id };
    onMeanwhile(false);
    const sent = api.patch("/outside-logins/{outside_login}", at, change, {
      version: read.version,
    });
    await sent.catch(async (thrown) => {
      if (toProblem(thrown).code === "version_old") {
        // What was read is of the server that one of the two saved, and may be another one than stands here now.
        setFound(undefined);
        onMeanwhile(true);
        await readAgain();
        // Where the form stays, so does the button, with what is wrong under it.
        if (!box.current?.isConnected) moveFocus(thing);
      }
      throw thrown;
    });
    say(words.saved);
    await readAgain();
    moveFocus(thing);
  };
  /** What may be a private key goes nowhere, and does not stay in the field either. */
  const checked = <T,>(pasted: string, made: () => T, empty: (value: string) => void): T => {
    try {
      return made();
    } catch (thrown) {
      if (mayBeKey(pasted)) empty("");
      throw thrown;
    }
  };
  const readIt = async () => {
    setFound(undefined);
    if (pasted.trim() === "") throw wrong(words.nothing);
    const asked = checked(pasted, () => metadataIn(pasted), setPasted);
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
    checked(issuer, () => typedIn(issuer), setIssuer);
    checked(signIn, () => typedIn(signIn), setSignIn);
    const one =
      certificate.trim() === ""
        ? []
        : [checked(certificate, () => certificateIn(certificate), setCertificate)];
    const all = [...kept, ...one];
    const given = { issuer: login.issuer ?? issuer, signIn, certificates: all };
    if (given.issuer.trim() === "" || given.signIn.trim() === "" || all.length === 0) {
      throw wrong(words.all);
    }
    await save(theirs(login, given));
  };
  return (
    <div className="stack" ref={box}>
      {same !== undefined && <p>{words.sameServer(same.title)}</p>}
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
              {certificates.length > 0 && (
                <p>{words.signs(certificates.map((one) => lastDay(one.ends_at)))}</p>
              )}
              {out.length > 0 && (
                <p>
                  {words.leftOut(out.map((one) => one.fingerprint))}
                  {certificates.length > 0 && ` ${words.takeOut}`}
                </p>
              )}
              {certificates.length === 0 && <p>{words.noneLeft}</p>}
            </>
          )}
        </div>
        {found !== undefined && same === undefined && certificates.length > 0 && (
          <ActionButton
            tone="main"
            label={words.save}
            busyLabel={words.saving}
            action={() =>
              save(
                theirs(login, {
                  issuer: found.said.issuer,
                  signIn: found.said.sign_in_address,
                  certificates: certificates.map((one) => one.pem),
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
