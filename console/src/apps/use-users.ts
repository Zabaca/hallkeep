import { useOrganization } from "../api/organization.ts";
import { useList } from "../api/read.ts";
import type { Users } from "./Secret.tsx";

/** Who can open an app, for what a change would take from them. Undefined until that is known. */
export const useUsers = (app: string): Users | undefined => {
  const { id } = useOrganization();
  const opens = useList("/apps/{app}/people", { app }, { opens: true });
  const organizations = useList("/apps/{app}/organizations", { app });
  if (opens.load.state !== "ready" || organizations.load.state !== "ready") return undefined;
  const others = organizations.load.value.filter((one) => one.id !== id && one.open).length;
  return { n: opens.load.value.length, more: opens.more !== undefined, others };
};
