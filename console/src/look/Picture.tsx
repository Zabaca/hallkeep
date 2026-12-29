import { useRef } from "react";
import type { Got } from "../api/client.ts";
import { type Read, readAgain } from "../api/read.ts";
import { Button } from "../kit/Button.tsx";
import { ProblemView } from "../kit/ProblemView.tsx";
import { ProblemError } from "../lib/problem.ts";
import { useAction } from "../lib/use-action.ts";
import { words } from "./Look.words.ts";
import type { Look } from "./look.ts";

/** The most that the server takes. A larger body it cannot even say this about. */
const LARGEST = 512 * 1024;

const base64Of = (file: File) =>
  new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result).replace(/^[^,]*,/, ""));
    reader.onerror = () => reject(reader.error);
    reader.readAsDataURL(file);
  });

/**
 * One of the two pictures. Choosing a file sends it: one request, as with the command, and nothing
 * else of the form goes with it.
 */
export const Picture = ({
  dark = false,
  look,
  read,
  send,
}: {
  dark?: boolean;
  look: Look;
  read: Read<Look>;
  /** Null takes the picture away. */
  send: (base64: string | null) => Promise<Got<Look>>;
}) => {
  const choosing = useAction();
  const taking = useAction();
  const input = useRef<HTMLInputElement>(null);
  const part = dark ? "picture_dark" : "picture";
  const own = look.set[part];
  const theirs = own === null && look.shown[part] !== null;
  const problem = choosing.problem ?? taking.problem;

  const done = (got: Got<Look>) => {
    read.put(got);
    readAgain();
  };
  const chosen = (file: File | undefined) => {
    if (file === undefined) return;
    taking.clear();
    choosing.run(async () => {
      if (file.size > LARGEST) throw new ProblemError(words.tooLarge);
      done(await send(await base64Of(file)));
    });
  };

  return (
    <fieldset className="field look-picture">
      <legend>{dark ? words.pictureDark : words.picture}</legend>
      <p className="help">{dark ? words.pictureDarkHelp : words.pictureHelp}</p>
      {own === null ? (
        <p className="soft small">{theirs ? words.theirs : words.none}</p>
      ) : (
        <p className={dark ? "look-shown dark" : "look-shown"}>
          <img src={own.address} width={own.width} height={own.height} alt={words.asNow} />
        </p>
      )}
      <div className="buttons">
        <Button
          busy={choosing.busy}
          busyLabel={words.sending}
          onClick={() => input.current?.click()}
        >
          {dark ? words.chooseDark : words.choose}
        </Button>
        {own !== null && (
          <Button
            tone="danger"
            busy={taking.busy}
            busyLabel={words.taking}
            onClick={() => {
              choosing.clear();
              taking.run(async () => done(await send(null)));
            }}
          >
            {dark ? words.takeAwayDark : words.takeAway}
          </Button>
        )}
      </div>
      <input
        ref={input}
        type="file"
        hidden
        accept="image/png,image/jpeg,image/webp"
        data-picture={part}
        onChange={(event) => {
          chosen(event.target.files?.[0]);
          // So that the same file can be chosen again.
          event.target.value = "";
        }}
      />
      {problem !== undefined && <ProblemView problem={problem} />}
    </fieldset>
  );
};
