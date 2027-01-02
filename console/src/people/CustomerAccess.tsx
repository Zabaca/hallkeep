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
  const namesOf = (of: { role: string | null }[]) => [
    ...new Set(of.flatMap(({ role }) => (role === null ? [] : [role]))),
  ];
  const kept = namesOf(ofGroups);
  // Compared by name: two roles of an app can have one title.
  const lost = namesOf(given).filter((name) => !kept.includes(name));
  /** With its short name where another role of the app has the same title. */
  const called = (name: string) => {
    const all = roles.state === "ready" ? roles.value : [];
    const title = all.find((one) => one.name === name)?.title;
    if (title === undefined) return name;
    const twice = all.some((one) => one.name !== name && one.title === title);
    return twice ? `${title} (${name})` : title;
  };
  const stays = kept.map(called);
  const goes = lost.map(called);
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
        {!has
          ? words.letWhat(app.title)
          : byGroup
            ? words.groupToo(app.title, stays)
            : words.takeWhat(app.title)}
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
            note={byGroup ? words.groupToo(app.title, stays) : words.staysIn(app.title)}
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
