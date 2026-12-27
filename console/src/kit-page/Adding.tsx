import { useEffect, useSyncExternalStore } from "react";
import { type Organization, OrganizationContext } from "../api/organization.ts";
import { Beside } from "../frame/Beside.tsx";
import { useOpen } from "../frame/use-open.ts";
import { Button } from "../kit/Button.tsx";
import { Field } from "../kit/Form.tsx";
import { RuledList } from "../kit/RuledList.tsx";
import { followLinks } from "../lib/address-bar.ts";
import { ready } from "../lib/load.ts";
import { ProblemError } from "../lib/problem.ts";
import { words as problems } from "../lib/problem.words.ts";
import { SavingForm } from "../save/SavingForm.tsx";
import { useAdding } from "../save/use-saving.ts";
import * as sample from "./sample.tsx";

const organization: Organization = {
  id: "northwind",
  name: "northwind-dental",
  title: "Northwind Dental",
  caller: { id: "mara", name: "Mara Lindqvist" },
  unverified: false,
  onePasskey: false,
  role: "owner",
  may: () => true,
};

interface Key {
  name: string;
  secret: string | null;
}

/** What was made, by what each try was sent with: as the API keeps it. */
let made: readonly { once: string; name: string }[] = [];
const listeners = new Set<() => void>();
const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};

/** As the API does it. The answer for "lost" never comes, and that for "slow" takes a while. */
const make = async (name: string, once: string): Promise<Key> => {
  const known = made.find((one) => one.once === once);
  if (known !== undefined) return { name: known.name, secret: null };
  made = [...made, { once, name }];
  for (const listener of listeners) listener();
  if (name === "slow") await sample.wait(1500);
  if (name === "lost") throw new ProblemError(problems.maybeMade);
  return { name, secret: `example-key-for-${name}` };
};

const Adding = ({ onMade }: { onMade?: () => void }) => {
  const adding = useAdding({
    name: "kit-key",
    empty: { name: "" },
    send: async ({ name }, once) => ({ value: await make(name, once) }),
    onMade: () => onMade?.(),
    secret: {
      label: "key",
      of: ({ secret }) => secret,
      // For a real key this also ends the one whose secret was lost.
      another: async (key) => ({ ...key, secret: `example-second-key-for-${key.name}` }),
    },
  });
  return (
    <SavingForm
      saving={adding}
      label="A key for an agent"
      submit="Make the key"
      busy="Making…"
      labels={{ name: "What the key is for" }}
    >
      <Field {...adding.field("name")} label="What the key is for" />
    </SavingForm>
  );
};

export const AddingWithSecret = () => (
  <OrganizationContext value={organization}>
    <Adding />
  </OrganizationContext>
);

/** The same form beside a list, where it can be closed while it is at it. */
export const KeysView = () => {
  const { open, show, close } = useOpen();
  const keys = useSyncExternalStore(subscribe, () => made);
  useEffect(followLinks, []);
  return (
    <OrganizationContext value={organization}>
      <Beside
        open={open}
        label="A new key"
        back="Agents and keys"
        onClose={close}
        list={
          <div className="stack-tight">
            <header className="section-head">
              <h1>Keys</h1>
              <Button onClick={() => show("new-key")}>Make a key</Button>
            </header>
            <RuledList
              label="Keys"
              of={ready(keys.map(({ once, name }) => ({ id: once, kind: "agent", name })))}
              empty={{ title: "No keys yet" }}
            />
            <p>
              <a href="/console/elsewhere">Another page of the console</a>
            </p>
          </div>
        }
      >
        <div className="stack">
          <h1>A new key</h1>
          <Adding onMade={close} />
        </div>
      </Beside>
    </OrganizationContext>
  );
};
