import { useEffect, useRef, useState } from "react";
import type { Answer } from "../../api/client.ts";
import { useApi } from "../../api/organization.ts";
import { type Read, readAgain } from "../../api/read.ts";
import { Handle } from "../../app/Page.tsx";
import { ActionButton } from "../../kit/Button.tsx";
import { moveFocus } from "../../lib/focus.ts";
import { heldTo } from "../held-to.ts";
import { words as page } from "./BySaml.words.ts";
import { words } from "./SameIds.words.ts";

type AppInFull = Answer<"get", "/apps/{app}">;
type Same = NonNullable<AppInFull["same_saml_id"]>;

/** The other apps with its id: whether they count as one with it, and the way to say that they do not. */
export const SameIds = ({
  read,
  app,
  may,
}: {
  read: Read<AppInFull>;
  app: AppInFull;
  may: boolean;
}) => {
  const api = useApi();
  const [pressed, setPressed] = useState(false);
  const after = useRef<HTMLDivElement>(null);
  const all = app.same_saml_id ?? [];
  const apart = all.filter((one) => one.another_account);
  const same = all.filter((one) => !one.another_account);
  const isOver = pressed && same.length === 0;
  // The button is gone once it has done its work, so the focus goes to what it says.
  useEffect(() => {
    if (isOver) moveFocus(after.current);
  }, [isOver]);
  if (all.length === 0) return null;
  const say = () =>
    heldTo(read, async (version) => {
      const body = { saml: { another_account: true } };
      read.put(await api.patch("/apps/{app}", { app: app.id }, body, { version }));
      setPressed(true);
      readAgain();
    });
  return (
    <div className="stack-tight">
      {apart.length > 0 && (
        <div ref={after} tabIndex={-1}>
          <p>
            {words.apart(apart.length)} <Names of={apart} />
          </p>
        </div>
      )}
      {same.length > 0 && (
        <>
          <p>
            {words.same(same.length)} <Names of={same} />
          </p>
          <p>{words.means}</p>
          {may && (
            <>
              <p>{page.own(app.title)}</p>
              <ActionButton label={page.another} busyLabel={page.saying} action={say} />
            </>
          )}
        </>
      )}
    </div>
  );
};

const Names = ({ of }: { of: Same }) =>
  of.map((one, at) => (
    <span key={one.id}>
      {at > 0 && ", "}
      <Handle kind="app" id={one.id} name={one.title} />
    </span>
  ));
