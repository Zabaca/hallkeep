import { type ComponentType, type ReactNode, useState } from "react";
import type { Answer, MyOrganization } from "../api/client.ts";
import { useApi } from "../api/organization.ts";
import { useAll } from "../api/read.ts";
import { useRoles } from "../apps/Role.tsx";
import { Tick } from "../apps/Tick.tsx";
import { CopyButton } from "../kit/CopyButton.tsx";
import { Field } from "../kit/Form.tsx";
import { SavingForm } from "../save/SavingForm.tsx";
import { useAdding } from "../save/use-saving.ts";
import { words } from "./Customers.words.ts";

type Made = Answer<"post", "/invitations">;

/** What the list of people also says and has where the organization is a customer of an app. */
export interface Customer {
  /** Of the person with this id: whether they can open the app, and with which role. */
  said?: (person: string) => string | undefined;
  /** Stands in place of the way to add people. */
  invite?: ReactNode;
  /** Said while nobody else is there, in place of what is said of the way to add people. */
  alone?: string;
}

export const CustomerPeople = ({
  app,
  list: List,
}: {
  app: NonNullable<MyOrganization["customer_of"]>;
  list: ComponentType<Customer>;
}) => {
  const opens = useAll("/apps/{app}/people", { app: app.app }).load;
  const roles = useRoles(app.app);
  const said = (id: string) => {
    if (opens.state !== "ready" || roles.state !== "ready") return undefined;
    const one = opens.value.find((of) => of.person.id === id);
    if (one === undefined) return undefined;
    if (!one.opens) return words.cannot(app.title);
    const called = one.roles.map(
      (name) => roles.value.find((role) => role.name === name)?.title ?? name,
    );
    return words.can(app.title, called.join(", "));
  };
  return <List said={said} invite={<Invite app={app} />} alone={words.alone} />;
};

/** One field and one button: whoever is invited comes as a member, with the app unless that is unticked. */
const Invite = ({ app }: { app: NonNullable<MyOrganization["customer_of"]> }) => {
  const api = useApi();
  const [made, setMade] = useState<Made>();
  const adding = useAdding<{ address: string; opens: boolean }, Made>({
    name: "new-customer-person",
    empty: { address: "", opens: true },
    send: ({ address, opens }, once) =>
      api.post("/invitations", {}, { address, ...(opens ? { app: app.app } : {}) }, { once }),
    onMade: setMade,
  });
  return (
    <div className="stack-tight">
      <SavingForm
        saving={adding}
        label={words.form}
        submit={words.invite}
        busy={words.busy}
        labels={{ address: words.address, opens: words.opens(app.title) }}
      >
        <Field {...adding.field("address")} label={words.address} />
        <Tick
          {...adding.field("opens")}
          label={words.opens(app.title)}
          note={words.opensNot}
          under
        />
      </SavingForm>
      {made !== undefined && (
        <div className="named" role="status">
          <p>{made.link === null ? words.sent(made.address) : words.pass(made.address)}</p>
          {made.link !== null && (
            <div className="secret-value">
              <code>{made.link}</code>
              <CopyButton text={made.link} what={words.link} />
            </div>
          )}
        </div>
      )}
    </div>
  );
};
