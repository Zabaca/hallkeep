import type { ReactNode } from "react";
import { useList } from "../api/read.ts";

/**
 * For the last owner whose date was held: whether there is another owner by now. Then a date that somebody else set is
 * for that one to answer, and Hallkeep refuses it to the person themselves.
 */
export const IfOtherOwner = ({
  id,
  children,
}: {
  id: string;
  children: (other: boolean) => ReactNode;
}) => {
  const owners = useList("/people", {}, { role: "owner" });
  if (owners.load.state === "loading") return null;
  return children(owners.load.state === "ready" && owners.load.value.some((one) => one.id !== id));
};
