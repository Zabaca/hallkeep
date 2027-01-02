import { type ComponentType, type ReactNode, useState } from "react";
import type { Answer, MyOrganization } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { useAll } from "../api/read.ts";
import { useRoles } from "../apps/Role.tsx";
import { Tick } from "../apps/Tick.tsx";
import { answers } from "../home/AgentAsk.tsx";
import { CopyButton } from "../kit/CopyButton.tsx";
import { Field } from "../kit/Form.tsx";
import { SavingForm } from "../save/SavingForm.tsx";
import { useForMaker } from "../save/unseen.ts";
import { useAdding } from "../save/use-saving.ts";
import { words } from "./Customers.words.ts";
import "../kit/Waiting.css";
import "./people.css";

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
  const invite = (
    <>
      <Asks />
      <Invite app={app} />
    </>
  );
  return <List said={said} invite={invite} alone={words.alone} />;
};

/** They have no Home, so what waits for this person's yes is said here, and listed on the server's page. */
const Asks = () => {
  const { role } = useOrganization();
  // All of them, since what another has to answer is not counted.
  const asks = useAll("/approvals", {}, { waiting: true });
  if (asks.load.state !== "ready") return null;
  const mine = asks.load.value.filter((one) => answers(role, one));
  const [first, ...others] = mine;
  if (first === undefined) return null;
  const one = others.length === 0;
  return (
    <p className="waiting asked">
      {one ? (
        <>
          {words.agent} “<bdi>{first.agent.name}</bdi>” {words.waits}
        </>
      ) : (
        words.asksMany(mine.length)
      )}{" "}
      <a className="link-button" href={one ? first.page : "/approvals"}>
        {words.answer}
      </a>
    </p>
  );
};

/** One field and one button: whoever is invited comes as a member, with the app unless that is unticked. */
const Invite = ({ app }: { app: NonNullable<MyOrganization["customer_of"]> }) => {
  const api = useApi();
  const forMaker = useForMaker();
  const [made, setMade] = useState<Made>();
  const adding = useAdding<{ address: string; opens: boolean }, Made & { unseen?: true }>({
    name: "new-customer-person",
    empty: { address: "", opens: true },
    send: async ({ address, opens }, once) => {
      const body = { address, ...(opens ? { app: app.app } : {}) };
      const answer = await api.post("/invitations", {}, body, { once });
      const of = { invitation: answer.value.id };
      return { ...answer, value: forMaker(answer.value, "link", of) };
    },
    // Without its link it would read as if a letter had gone. Who asked is told once they are back.
    onMade: (answer) => setMade(answer.unseen ? undefined : answer),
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
        <Tick {...adding.field("opens")} label={words.opens(app.title)} note={words.opensNot} />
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
