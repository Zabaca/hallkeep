import { useEffect, useId, useRef, useState } from "react";
import type { Answer } from "../api/client.ts";
import { type Read, useRead } from "../api/read.ts";
import { Choice } from "../apps/Choice.tsx";
import { ProblemView } from "../kit/ProblemView.tsx";
import { words } from "./Look.words.ts";
import { type Shade, shaded } from "./shade.ts";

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

/** Where in the small view the part of the page with the colour begins: level with the field beside it. */
const LEVEL = 32;
/** How much smaller than the page the small view is, as Look.css has it. */
const SMALL = 0.28;

/**
 * Moves the page up in the small view as far as its colour begins. Where that is depends on the line, the
 * picture and the title above it, so it is asked once the page is drawn.
 */
const level = ({ currentTarget: frame }: { currentTarget: HTMLIFrameElement }) => {
  const filled = frame.contentDocument?.querySelector<HTMLElement>(".answer");
  if (filled) frame.style.marginTop = `${LEVEL - filled.offsetTop * SMALL}px`;
};

/** How the view is drawn. */
interface Drawn {
  shade: Shade;
  /**
   * Given to the full view, which has the choice of the shade over it. Without it, the view is the small one
   * that stands beside the colour where the full one is out of sight: for the eye alone.
   */
  onShade?: (shade: Shade) => void;
}

/**
 * The sign-in page itself, as the server draws it, small and at the width of a phone. The frame runs no
 * script and sends no form, and nothing in it can be reached: it is a picture of the page.
 */
const View = ({ read, of, shade, onShade }: Drawn & { read: Read<Page>; of: string }) => {
  // What was drawn last stays until the next one is there.
  const last = useRef<string>(undefined);
  if (read.load.state === "ready") last.current = read.load.value.page;
  const said = useId();
  const frame = last.current !== undefined && (
    <iframe
      title={words.preview}
      sandbox="allow-same-origin"
      srcDoc={shaded(last.current, shade)}
      onLoad={onShade === undefined ? level : undefined}
      inert
    />
  );

  if (onShade === undefined)
    return (
      <div className="look-small" aria-hidden="true">
        <div className="look-window">{frame}</div>
      </div>
    );

  return (
    <figure className="look-preview">
      <Choice
        name={`${said}-shade`}
        legend={words.shownOn}
        options={[
          { id: "light", label: words.shades.light },
          { id: "dark", label: words.shades.dark },
        ]}
        value={shade}
        onChange={onShade}
      />
      {read.load.state === "failed" ? (
        <ProblemView problem={read.load.problem} onRetry={read.load.retry} />
      ) : (
        <div
          className="look-window"
          role="img"
          aria-label={words.previewOn[shade]}
          aria-describedby={said}
        >
          {frame}
        </div>
      )}
      <figcaption className="soft small" id={said}>
        {of} {words.follows}
      </figcaption>
    </figure>
  );
};

interface Tried extends Drawn {
  /** A colour that is not saved: empty for none. Undefined for what is saved. */
  colour: string | undefined;
  /** What it shows, in a sentence. */
  of: string;
}

const asked = (colour: string | undefined) => (colour === undefined ? {} : { colour });

/** With the organization's look, which apps take that have none of their own. */
export const OrganizationPreview = ({ colour, ...drawn }: Tried) => {
  const read = useRead("/look/preview", {}, asked(useSettled(colour)));
  return <View read={read} {...drawn} />;
};

export const AppPreview = ({ app, colour, ...drawn }: Tried & { app: string }) => {
  const read = useRead("/apps/{app}/look/preview", { app }, asked(useSettled(colour)));
  return <View read={read} {...drawn} />;
};
