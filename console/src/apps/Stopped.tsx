import { useState } from "react";
import { useRead } from "../api/read.ts";
import { Loaded } from "../kit/Loaded.tsx";
import { Explained } from "./Explained.tsx";
import { words } from "./Try.words.ts";

interface Props {
  /** What stands there before it is opened. */
  summary: string;
  reference: string;
  /** Where the reader can type an address that is not offered as a button. */
  onType: () => void;
  onMended: (address?: string) => void;
}

/**
 * Why something in the app's name was stopped, for who asks. Told the careful way: it may be
 * anybody's.
 */
export const Stopped = (props: Props) => {
  const [open, setOpen] = useState(false);
  return (
    <details className="quiet-details" onToggle={(event) => setOpen(event.currentTarget.open)}>
      <summary>{props.summary}</summary>
      {open && <Why {...props} />}
    </details>
  );
};

const Why = ({ reference, onType, onMended }: Props) => {
  const explanation = useRead("/explanation", {}, { reference });
  return (
    <Loaded of={explanation.load} what={words.title}>
      {(one) => <Explained of={one} onType={onType} onMended={onMended} />}
    </Loaded>
  );
};
