import { createContext, useContext, useMemo } from "react";
import { type Api, apiOf, type MyOrganization, type Permission } from "./client.ts";

/** The organization that the page is about, and who the reader is in it. */
export interface Organization {
  id: string;
  /** Its short name, which stands in the address. */
  name: string;
  title: string;
  /** The reader's place in it. */
  caller: { id: string; name: string };
  /** Nothing has shown yet that the reader's address is theirs, so no app is told it. */
  unverified: boolean;
  /** The reader has one passkey and nothing else to sign in with. */
  onePasskey: boolean;
  /** The app that it is a customer of. Its admin has three places, and no more in the menu. */
  customerOf?: MyOrganization["customer_of"];
  role: NonNullable<MyOrganization["role"]>;
  may: (permission: Permission) => boolean;
}

/** None when the reader cannot do anything there at the moment. */
export const organizationOf = (
  mine: MyOrganization,
  onePasskey: boolean,
): Organization | undefined => {
  const { id, name, title, caller_id, caller_name, role, permissions } = mine;
  if (role === null || caller_id === null) return undefined;
  const caller = { id: caller_id, name: caller_name ?? "" };
  const unverified = mine.address_is_verified === false;
  const may = (one: Permission) => permissions.includes(one);
  const customerOf = mine.customer_of;
  return { id, name, title, caller, unverified, onePasskey, customerOf, role, may };
};

export const OrganizationContext = createContext<Organization | undefined>(undefined);

export const useOrganization = (): Organization => {
  const organization = useContext(OrganizationContext);
  if (organization === undefined) throw new Error("used outside an organization's pages");
  return organization;
};

/** By the id, because the short name can be changed while the page is open. */
export const useApi = (): Api => {
  const { id } = useOrganization();
  return useMemo(() => apiOf(id), [id]);
};
