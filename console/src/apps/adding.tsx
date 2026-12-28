/* What the two forms that add an app share. */

import type { useApi } from "../api/organization.ts";
import { useOrganization } from "../api/organization.ts";
import { useList } from "../api/read.ts";
import { useOpen } from "../frame/use-open.ts";
import { Checks } from "../kit/Form.tsx";
import { ProblemError } from "../lib/problem.ts";
import { words } from "./AddApp.words.ts";

const OFFERED = 6;

export const missing = (field: string, title: string) =>
  new ProblemError({ code: "value_missing", title, detail: "", field });

/** Gives each of those who were ticked access to the app that was just added. */
export const letIn = async (
  api: ReturnType<typeof useApi>,
  app: string,
  chosen: readonly string[],
  caller: string,
  once: string,
) => {
  for (const who of chosen) {
    const to = who === caller ? { person: who } : { group: who };
    await api.post("/access", {}, { app, ...to }, { once: `${once}-${who}` });
  }
};

/** Who can use the new app: whoever adds it, and groups. */
export const WhoCan = (field: {
  name: string;
  value: readonly string[];
  onChange: (value: string[]) => void;
}) => {
  const { caller } = useOrganization();
  const groups = useList("/groups", {});
  const all = groups.load.state === "ready" ? groups.load.value : [];
  // Not every group of a large organization: the rest are let in on the app's page.
  const offered = all.filter((group, at) => at < OFFERED || field.value.includes(group.id));
  return (
    <>
      {groups.load.state === "loading" && <span data-coming hidden />}
      <Checks
        {...field}
        legend={words.who}
        help={words.whoHelp}
        options={[
          { id: caller.id, label: words.me(caller.name) },
          ...offered.map((group) => ({ id: group.id, label: group.title })),
        ]}
      />
    </>
  );
};

/** Back to the list of apps that can be added. */
export const ChooseAnother = () => {
  const { show } = useOpen();
  return (
    <p>
      <button type="button" className="link-button" onClick={() => show("new-app")}>
        {words.another}
      </button>
    </p>
  );
};
