import { useOrganization } from "../api/organization.ts";
import { type Read, useRead } from "../api/read.ts";
import { Section, Thing } from "../app/Page.tsx";
import { theDate } from "../apps/when.ts";
import { buttonClass } from "../kit/Button.tsx";
import { Values } from "../kit/Values.tsx";
import { ready } from "../lib/load.ts";
import { words as area } from "./area.words.ts";
import { Buttons } from "./Buttons.tsx";
import { LetIn } from "./LetIn.tsx";
import { words } from "./Outside.words.ts";
import { type Login, stageOf, whatIsSet, whereItLeads } from "./outside.ts";
import Saml from "./Saml.tsx";
import { words as saml } from "./Saml.words.ts";
import { Settings } from "./Settings.tsx";
import { TurnOn } from "./TurnOn.tsx";

const under = (login: Login) => {
  const stage = stageOf(login);
  const said = login.kind === "saml" ? saml.under : words.one.under;
  if (stage !== "ready") return said[stage];
  return said.ready(theDate(login.tried_at ?? ""));
};

/** One outside login: what is to be done with it next, and then what is set. */
export default function OutsideLogin({ id }: { id: string }) {
  const read = useRead("/outside-logins/{outside_login}", { outside_login: id });
  const all = useRead("/outside-logins", {});
  const kinds = all.load.state === "ready" ? all.load.value.kinds : [];
  return (
    <Thing of={read.load} kind={area.one} title={(it) => it.title} under={under}>
      {(login) =>
        login.kind === "saml" ? (
          <Saml login={login} read={read} />
        ) : (
          <Whole
            login={login}
            read={read}
            foundAt={kinds.find((one) => one.kind === login.kind)?.found_at}
          />
        )
      }
    </Thing>
  );
}

const Whole = ({
  login,
  read,
  foundAt,
}: {
  login: Login;
  read: Read<Login>;
  foundAt: string | undefined;
}) => {
  const organization = useOrganization();
  const may = organization.may("change_organization");
  const stage = stageOf(login);
  const came = useRead("/outside-logins/{outside_login}/let-in", { outside_login: login.id });
  const address = ready([
    { label: words.one.returnLabel, value: login.return_address, exact: true },
  ]);
  return (
    <>
      {may && stage === "missing" && (
        <Section title={words.one.returnTitle(words.names[login.kind])}>
          <Values label={words.one.returnLabel} of={address} />
          {foundAt !== undefined && <p>{foundAt}</p>}
        </Section>
      )}
      {may && stage === "untried" && (
        <Section title={words.one.tryTitle}>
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
          <p className="soft">{words.one.tryNote}</p>
        </Section>
      )}
      {may && stage === "ready" && <TurnOn login={login} read={read} />}
      {may && <LetIn login={login} />}
      <Section title={words.one.settings}>
        {may ? <Settings login={login} read={read} /> : <p>{words.one.cannot}</p>}
        {stage === "on" && (
          <Values
            label={words.one.set}
            of={ready([
              ...whereItLeads(login, organization.may("read_audit_log")),
              ...whatIsSet(login),
            ])}
          />
        )}
        {stage !== "missing" && <Values label={words.one.returnLabel} of={address} />}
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
};
