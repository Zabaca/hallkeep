import { useRef } from "react";
import type { MyOrganization } from "../api/client.ts";
import { useApi } from "../api/organization.ts";
import { readAgain, useList } from "../api/read.ts";
import { useRoles } from "../apps/Role.tsx";
import { ActionButton } from "../kit/Button.tsx";
import { Confirm } from "../kit/Confirm.tsx";
import { moveFocus } from "../lib/focus.ts";
import { words } from "./Customers.words.ts";

/**
 * The app that the organization is a customer of, given to this person or taken from them where they are open. It
 * stands in no list of apps there, so this is where it is looked for. Where a group alone gives it, that is said
 * instead. Where a role would go with it, one that no group gives them too, taking it asks first.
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
  // Also where it does not open, such as while it is off: what a group gives them stays then too.
  const opens = useList("/people/{person}/apps", { person });
  const roles = useRoles(app.app);
  /** The question goes with its button, so the focus goes to the one that gives it back. */
  const asked = useRef(false);
  if (access.load.state !== "ready" || opens.load.state !== "ready") return null;
  const given = access.load.value.filter((one) => one.group === null);
  const has = given.length > 0;
  const ofGroups = opens.load.value
    .filter((one) => one.app.id === app.app)
    .flatMap((one) => one.access.filter((way) => way.group !== null));
  const byGroup = ofGroups.length > 0;
  if (!has && byGroup) return <p className="soft">{words.byGroup(app.title)}</p>;
  const titles = (of: { role: string | null }[]) =>
    [...new Set(of.flatMap(({ role }) => (role === null ? [] : [role])))].map((role) => {
      const known = roles.state === "ready" ? roles.value.find((one) => one.name === role) : null;
      return known?.title ?? role;
    });
  const stays = titles(ofGroups);
  const goes = titles(given).filter((title) => !stays.includes(title));
  const change = async () => {
    if (!has) await api.post("/access", {}, { app: app.app, person });
    for (const one of given) await api.remove("/access/{access}", { access: one.id });
    readAgain();
  };
  return (
    <div
      className="stack-tight"
      ref={(element) => {
        if (element === null || has || !asked.current) return;
        asked.current = false;
        moveFocus(element.querySelector("button"));
      }}
    >
      <p className="soft">
        {has ? words.takeWhat(app.title) : words.letWhat(app.title)}
        {has && byGroup && ` ${words.groupToo(stays)}`}
      </p>
      <div className="buttons">
        {goes.length > 0 ? (
          <Confirm
            trigger={words.take(app.title)}
            tone="plain"
            title={words.takeAsk(app.title)}
            lost={[
              words.roleGoes(goes.join(", "), app.title),
              ...(byGroup ? [] : [words.noRoleBack(app.title), words.signedOut(app.title)]),
            ]}
            note={byGroup ? words.groupToo(stays) : words.staysIn(app.title)}
            yes={{
              label: words.takeYes(app.title),
              busyLabel: words.taking,
              action: async () => {
                asked.current = true;
                await change();
              },
            }}
            no={words.takeNo}
          />
        ) : (
          <ActionButton
            label={has ? words.take(app.title) : words.let(app.title)}
            busyLabel={has ? words.taking : words.letting}
            action={change}
          />
        )}
      </div>
    </div>
  );
};
