import { Button, Dialog, DialogTrigger, Popover } from "react-aria-components";
import { words } from "./CopyAs.words.ts";
import { CopyButton } from "./CopyButton.tsx";
import "./CopyAs.css";

export interface Copies {
  command?: string | undefined;
  file?: string | undefined;
}

/** The command, and where there is one the file, that makes what is on screen. */
export const CopyAs = ({ command, file }: Copies) => (
  <DialogTrigger>
    <Button className="copy-as">{words.open}</Button>
    <Popover className="popover copy-as-popover" placement="bottom end">
      <Dialog className="copy-as-dialog" aria-label={words.title}>
        {[
          { kind: words.command, text: command },
          { kind: words.file, text: file },
        ].map(
          ({ kind, text }) =>
            text !== undefined && (
              <div key={kind} className="copy-as-block">
                <div className="copy-as-head">
                  <b>{kind}</b>
                  <CopyButton text={text} what={kind.toLowerCase()} />
                </div>
                <pre className="code">{text}</pre>
              </div>
            ),
        )}
      </Dialog>
    </Popover>
  </DialogTrigger>
);
