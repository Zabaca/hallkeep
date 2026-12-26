import { buttonClass } from "../kit/Button.tsx";

/** The app in a new tab, to sign in to it. Pressing it starts the watch for that sign-in. */
export const Open = ({
  address,
  label,
  waits,
  onPress,
}: {
  address: string | undefined;
  label: string;
  /** Whether this is what there is to do now. */
  waits: boolean;
  onPress: () => void;
}) =>
  address === undefined ? null : (
    <div className="buttons">
      <a
        className={buttonClass(waits ? "go" : "main")}
        href={address}
        target="_blank"
        rel="noopener"
        onClick={onPress}
      >
        {label}
      </a>
    </div>
  );
