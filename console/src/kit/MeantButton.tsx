import { type ComponentProps, type RefObject, useState } from "react";
import { usePressedAnew } from "../lib/use-pressed-anew.ts";
import { Button } from "./Button.tsx";

/**
 * For what cannot be taken back and comes up under a press. It can lie where the button was that opened it, so the second
 * press of a double click would say yes to what nobody has read. So it takes only a press that began after `seen` was in
 * view for half a second, and shows until then that it takes none. What can come up out of sight, where a screen reader
 * finds it all the same, has no `seen`: then the half second is that since it is there.
 */
export const MeantButton = ({
  seen,
  "aria-disabled": off = false,
  ...rest
}: Omit<ComponentProps<typeof Button>, `on${string}Capture`> & {
  seen?: RefObject<HTMLElement | null>;
}) => {
  const [takes, setTakes] = useState(false);
  const anew = usePressedAnew(true, seen, setTakes);
  return <Button {...rest} {...anew} aria-disabled={takes ? off : true} />;
};
