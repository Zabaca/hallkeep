import { useEffect, useRef, useState } from "react";
import type { Answer } from "../api/client.ts";
import { type Read, useRead } from "../api/read.ts";
import { ProblemView } from "../kit/ProblemView.tsx";
import { words } from "./Look.words.ts";

/** How long a colour has to stand still before the page is drawn with it: a picker sends many. */
const SETTLES = 250;

const useSettled = <T,>(value: T): T => {
  const [settled, setSettled] = useState(value);
  useEffect(() => {
    const waits = setTimeout(() => setSettled(value), SETTLES);
    return () => clearTimeout(waits);
  }, [value]);
  return settled;
};

type Page = Answer<"get", "/look/preview">;

/**
 * The sign-in page itself, as the server draws it, small and at the width of a phone. The frame runs no
 * script and sends no form, and nothing in it can be reached: it is a picture of the page.
 */
const View = ({ read, of }: { read: Read<Page>; of: string }) => {
  // What was drawn last stays until the next one is there.
  const last = useRef<string>(undefined);
  if (read.load.state === "ready") last.current = read.load.value.page;

  return (
    <figure className="look-preview">
      {read.load.state === "failed" ? (
        <ProblemView problem={read.load.problem} onRetry={read.load.retry} />
      ) : (
        <div className="look-window" role="img" aria-label={words.preview}>
          {last.current !== undefined && (
            <iframe title={words.preview} sandbox="allow-same-origin" srcDoc={last.current} inert />
          )}
        </div>
      )}
      <figcaption className="soft small">
        {of} {words.follows}
      </figcaption>
    </figure>
  );
};

interface Tried {
  /** A colour that is not saved: empty for none. Undefined for what is saved. */
  colour: string | undefined;
}

const asked = (colour: string | undefined) => (colour === undefined ? {} : { colour });

/** With the organization's look, which apps take that have none of their own. */
export const OrganizationPreview = ({ colour }: Tried) => {
  const read = useRead("/look/preview", {}, asked(useSettled(colour)));
  return <View read={read} of={words.previewOfApps} />;
};

export const AppPreview = ({ app, colour }: Tried & { app: string }) => {
  const read = useRead("/apps/{app}/look/preview", { app }, asked(useSettled(colour)));
  return <View read={read} of={words.previewOfApp} />;
};
