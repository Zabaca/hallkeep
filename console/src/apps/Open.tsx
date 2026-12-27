import type { MouseEvent } from "react";
import { buttonClass } from "../kit/Button.tsx";
import { words } from "./Open.words.ts";

/** For so long the new tab waits for what is noted first, and then it goes without. */
export const WAITS = 3_000;

/**
 * The app in a new tab, to sign in to it. A press first notes what there is before the app is
 * opened, so that the sign-in that follows can be told from an earlier one.
 */
export const Open = ({
  address,
  label,
  waits,
  unnoted,
  onPress,
}: {
  address: string | undefined;
  label: string;
  /** Whether this is what there is to do now. */
  waits: boolean;
  /** Whether it was opened the last time without what there was before being noted. */
  unnoted: boolean;
  /** Done when the app may be opened. */
  onPress: () => Promise<void>;
}) => {
  if (address === undefined) return null;
  const press = (event: MouseEvent) => {
    const plain = !(event.metaKey || event.ctrlKey || event.shiftKey || event.altKey);
    // Empty for the moment, and filled only when what was there is noted.
    const tab = plain ? window.open("", "_blank") : null;
    if (tab === null) {
      onPress();
      return;
    }
    event.preventDefault();
    tab.opener = null;
    const late = new Promise((go) => setTimeout(go, WAITS));
    Promise.race([onPress(), late]).finally(() => tab.location.replace(address));
  };
  return (
    <>
      <div className="buttons">
        <a
          className={buttonClass(waits ? "go" : "main")}
          href={address}
          target="_blank"
          rel="noopener"
          onClick={press}
        >
          {label}
        </a>
      </div>
      {unnoted && <p role="status">{words.unnoted}</p>}
    </>
  );
};
