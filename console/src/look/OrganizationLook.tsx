import { useApi, useOrganization } from "../api/organization.ts";
import { useRead } from "../api/read.ts";
import { Thing } from "../app/Page.tsx";
import { words } from "./Look.words.ts";
import { LookForm } from "./LookForm.tsx";
import { summary } from "./look.ts";

/** Of the organization, among its settings. */
export const OrganizationLook = () => {
  const api = useApi();
  const organization = useOrganization();
  const read = useRead("/look", {});
  return (
    <Thing of={read.load} kind={words.kind} title={() => words.title} under={summary}>
      {(look) =>
        organization.may("change_organization") ? (
          <LookForm
            look={look}
            at={{
              name: "organization.look",
              read,
              change: (body, version) => api.patch("/look", {}, body, { version }),
              picture: (dark, picture) => {
                const path = dark ? "/look/picture-dark" : "/look/picture";
                return picture === null ? api.remove(path, {}) : api.put(path, {}, { picture });
              },
            }}
          />
        ) : (
          <p>{words.cannot}</p>
        )
      }
    </Thing>
  );
};
