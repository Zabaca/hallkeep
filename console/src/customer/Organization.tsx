import { useState } from "react";
import { useApi, useOrganization } from "../api/organization.ts";
import { addressIn } from "../app/areas.ts";
import { Page, PageHead, Section } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { Button, buttonClass } from "../kit/Button.tsx";
import { Confirm } from "../kit/Confirm.tsx";
import { words } from "./Organization.words.ts";
import "../apps/apps.css";

export default function Organization() {
  const organization = useOrganization();
  const { show } = useOpen();
  return (
    <Page title={words.title}>
      <div className="stack-tight named">
        <PageHead title={organization.title} />
        {organization.may("change_organization") && (
          <Section title={words.name}>
            <div className="buttons">
              <Button onClick={() => show("setting.name")}>{words.rename}</Button>
            </div>
          </Section>
        )}
        {organization.may("read_audit_log") && (
          <Section title={words.log}>
            <p>
              <a href={addressIn(organization.name, "audit-log")}>{words.readLog}</a>
            </p>
          </Section>
        )}
        {organization.role === "owner" && <Ending />}
      </div>
    </Page>
  );
}

/** Offered once they have taken the log: after this nobody reads it here. */
const Ending = () => {
  const api = useApi();
  const organization = useOrganization();
  const [taken, setTaken] = useState(false);
  const { id, name, title } = organization;
  const app = organization.customerOf?.title ?? "";
  const from = organization.customerOf?.from ?? "";
  return (
    <Section title={words.end.title}>
      <p>{words.end.what(title, from)}</p>
      <p>{words.end.stays(title, app, from)}</p>
      <div className="buttons">
        <a
          className={buttonClass()}
          href={`/api/v1/organizations/${id}/audit-log/export`}
          download="audit-log.jsonl"
          onClick={() => setTaken(true)}
        >
          {words.end.download}
        </a>
        {taken && (
          <Confirm
            trigger={words.end.trigger(title)}
            title={words.end.ask(title)}
            lost={words.end.lost(title, app)}
            yes={{
              label: words.end.yes(title),
              busyLabel: words.end.busy,
              action: async () => {
                await api.post("/end", {}, { name });
                window.location.assign("/apps");
              },
            }}
            no={words.end.no(title)}
          />
        )}
      </div>
    </Section>
  );
};
