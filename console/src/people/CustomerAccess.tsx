import type { MyOrganization } from "../api/client.ts";
import { useApi } from "../api/organization.ts";
import { readAgain, useList } from "../api/read.ts";
import { ActionButton } from "../kit/Button.tsx";
import { words } from "./Customers.words.ts";

/**
 * The app that the organization is a customer of, given to this person or taken from them where they are open. It
 * stands in no list of apps there, so this is where it is looked for. Where a group alone gives it, that is said
 * instead.
 */
export const CustomerAccess = ({
  person,
  app,
}: {
  person: string;
  app: NonNullable<MyOrganization["customer_of"]>;
}) => {
  const api = useApi();
  const access = useList("/access", {}, { app: app.app, person });
  const opens = useList("/people/{person}/apps", { person }, { opens: true });
  if (access.load.state !== "ready" || opens.load.state !== "ready") return null;
  const given = access.load.value.filter((one) => one.group === null);
  const has = given.length > 0;
  const byGroup = opens.load.value.some(
    (one) => one.app.id === app.app && one.access.some((way) => way.group !== null),
  );
  if (!has && byGroup) return <p className="soft">{words.byGroup(app.title)}</p>;
  return (
    <div className="stack-tight">
      <p className="soft">
        {has ? words.takeWhat(app.title) : words.letWhat(app.title)}
        {has && byGroup && ` ${words.groupToo}`}
      </p>
      <ActionButton
        label={has ? words.take(app.title) : words.let(app.title)}
        busyLabel={has ? words.taking : words.letting}
        action={async () => {
          if (!has) await api.post("/access", {}, { app: app.app, person });
          for (const one of given) await api.remove("/access/{access}", { access: one.id });
          readAgain();
        }}
      />
    </div>
  );
};
