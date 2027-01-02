import { useEffect, useRef, useState } from "react";
import { useOrganization } from "../api/organization.ts";
import { type Read, useRead } from "../api/read.ts";
import { Section } from "../app/Page.tsx";
import { buttonClass } from "../kit/Button.tsx";
import { Values } from "../kit/Values.tsx";
import { ready } from "../lib/load.ts";
import { Buttons } from "./Buttons.tsx";
import { LetIn } from "./LetIn.tsx";
import { words } from "./Outside.words.ts";
import { type Login, stageOf, whereItLeads } from "./outside.ts";
import { words as saml } from "./Saml.words.ts";
import { type After, AfterOneWent } from "./SamlAfter.tsx";
import { Certificates } from "./SamlCertificates.tsx";
import { Ours } from "./SamlOurs.tsx";
import { SamlSettings } from "./SamlSettings.tsx";
import { Theirs } from "./SamlTheirs.tsx";
import { TurnOn } from "./TurnOn.tsx";

/** One login by SAML: what each side has to know of the other, the try, and the certificates. */
export default function Saml({ login, read }: { login: Login; read: Read<Login> }) {
  const organization = useOrganization();
  const may = organization.may("change_organization");
  const stage = stageOf(login);
  const came = useRead("/outside-logins/{outside_login}/let-in", { outside_login: login.id });
  const connected = came.load.state === "ready" ? came.load.value.people.connected : 0;
  const [wasMeanwhile, setWasMeanwhile] = useState(false);
  // What the answer to taking a certificate away said, which no later reading says again.
  const [after, setAfter] = useState<After | undefined>(undefined);
  const told = useRef<HTMLDivElement>(null);
  // It stands at the top, and whoever pressed is further down.
  useEffect(() => {
    if (after !== undefined) told.current?.scrollIntoView({ block: "center" });
  }, [after]);
  const isInUse = login.enabled || connected > 0;
  return (
    <>
      {wasMeanwhile && stage !== "missing" && (
        <p role="alert">
          <b>{saml.theirs.meanwhile(login.issuer ?? "", login.saml?.sign_in_address ?? "")}</b>
        </p>
      )}
      {after !== undefined && (
        <div role="alert" ref={told}>
          <AfterOneWent of={after} />
        </div>
      )}
      {may && stage === "missing" && (
        <>
          <Section title={saml.ours.title}>
            <Ours login={login} />
          </Section>
          <Section title={saml.theirs.title}>
            <Theirs login={login} read={read} onMeanwhile={setWasMeanwhile} />
          </Section>
        </>
      )}
      {may && (stage === "untried" || (stage === "on" && login.tried_at === null)) && (
        <Section title={words.one.tryTitle}>
          {stage === "on" && <p>{saml.trying.on}</p>}
          <p>
            <a
              className={buttonClass("main")}
              href={login.try_address}
              target="_blank"
              rel="noopener"
            >
              {words.one.tryIt}
            </a>
          </p>
          <p className="soft">{saml.trying.note}</p>
          <p className="soft">{saml.trying.no}</p>
        </Section>
      )}
      {may && stage === "ready" && <TurnOn login={login} read={read} />}
      {may && <LetIn login={login} />}
      {login.saml !== null && login.saml.certificates.length > 0 && (
        <Certificates login={login} read={read} may={may} isInUse={isInUse} onAfter={setAfter} />
      )}
      <Section title={words.one.settings}>
        {may ? (
          <SamlSettings login={login} read={read} isInUse={isInUse} />
        ) : (
          <p>{words.one.cannot}</p>
        )}
        {stage !== "missing" && (
          <Values
            label={words.one.set}
            of={ready(whereItLeads(login, organization.may("read_audit_log")))}
          />
        )}
        {may && stage !== "missing" && (
          <details>
            <summary>{saml.ours.again}</summary>
            <Ours login={login} />
          </details>
        )}
        {may && stage === "ready" && (
          <p>
            <a href={login.try_address} target="_blank" rel="noopener">
              {words.one.tryAgain}
            </a>
          </p>
        )}
      </Section>
      <Buttons login={login} read={read} came={came.load} />
    </>
  );
}
