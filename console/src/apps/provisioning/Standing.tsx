import { useEffect, useRef } from "react";
import { useList } from "../../api/read.ts";
import { words } from "./Accounts.words.ts";
import { hasNone, type Provisioning, troublesIn, WAITING_PAGE } from "./looked.ts";
import { LATER, useNowAndThen } from "./use-now-and-then.ts";

/**
 * For how many Hallkeep looks after the accounts, and those that go no further by themselves. The API counts the latter
 * as one number, and says of each whether somebody's word is missing or the app has refused it, which nobody's word helps
 * with. The questions themselves are asked below once the app is looked after. Whom the app has refused an account it counts as known as well. Of those not read here only the number is known.
 */
export const Standing = ({ is, isDoing }: { is: Provisioning; isDoing: boolean }) => {
  const { title } = is.app;
  if (is.waiting > 0) return <Waits is={is} isDoing={isDoing} />;
  return is.state === "setting_up" ? null : <p>{words.now(title, is.known)}</p>;
};

const Waits = ({ is, isDoing }: Parameters<typeof Standing>[0]) => {
  const list = useList("/apps/{app}/provisioning/waiting", { app: is.app.id }, {}, WAITING_PAGE);
  const { fresh, load } = list;
  useNowAndThen(isDoing ? LATER : undefined, fresh);
  const many = useRef(is.waiting);
  useEffect(() => {
    if (many.current !== is.waiting) void fresh().catch(() => undefined);
    many.current = is.waiting;
  }, [is.waiting, fresh]);
  const { title } = is.app;
  if (load.state !== "ready" && load.state !== "failed") return null;
  const read = load.state === "ready" ? load.value : [];
  const troubles = troublesIn(read);
  const undone = troubles.reduce((all, [, some]) => all + some, 0);
  const isAll = load.state === "ready" && list.more === undefined;
  const asked = is.waiting - undone;
  return (
    <>
      {is.state !== "setting_up" && (
        <p>{words.now(title, isAll ? is.known - read.filter(hasNone).length : undefined)}</p>
      )}
      {!isAll && <p>{words.goNoFurther(title, is.waiting)}</p>}
      {isAll && asked > 0 && is.state !== "on" && <p>{words.waiting(asked)}</p>}
      {troubles.map(([trouble, some]) => (
        <p key={trouble}>
          {words.undone(title, some, isAll)} {trouble} {words.undoneFix(title)}
        </p>
      ))}
    </>
  );
};
