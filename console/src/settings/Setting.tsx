import { useRead } from "../api/read.ts";
import { Thing } from "../app/Page.tsx";
import { Certificate } from "../apps/saml/certificate/Certificate.tsx";
import { NotFound } from "../frame/States.tsx";
import { OrganizationLook } from "../look/OrganizationLook.tsx";
import { Agents } from "./Agents.tsx";
import { Domains } from "./Domains.tsx";
import { Kept } from "./Kept.tsx";
import { Lasting } from "./Lasting.tsx";
import { Mail } from "./Mail.tsx";
import { Naming } from "./Naming.tsx";
import { SignIn } from "./SignIn.tsx";
import { lastingNow, signInNow } from "./summaries.ts";
import { words } from "./words.ts";
import "./Settings.css";

/** One group of settings, beside the list of them. */
export default function Setting({ id }: { id: string }) {
  if (id === "signin") return <SignInPage />;
  if (id === "domains") return <Domains />;
  if (id === "lasting") return <LastingPage />;
  if (id === "agents") return <Agents />;
  if (id === "mail") return <Mail />;
  if (id === "log") return <Kept />;
  if (id === "name") return <Naming />;
  if (id === "look") return <OrganizationLook />;
  if (id === "certificate") return <Certificate />;
  return <NotFound home="." />;
}

const SignInPage = () => {
  const rules = useRead("/rules", {});
  return (
    <Thing of={rules.load} kind={words.title} title={() => words.groups.signin} under={signInNow}>
      {(it) => <SignIn rules={it} read={rules} />}
    </Thing>
  );
};

const LastingPage = () => {
  const rules = useRead("/rules", {});
  return (
    <Thing of={rules.load} kind={words.title} title={() => words.groups.lasting} under={lastingNow}>
      {(it) => <Lasting rules={it} read={rules} />}
    </Thing>
  );
};
