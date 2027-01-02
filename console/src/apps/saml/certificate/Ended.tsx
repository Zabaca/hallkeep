import { useList } from "../../../api/read.ts";
import { inASentence } from "../../when.ts";
import { words } from "./Certificate.words.ts";

/** So many are shown. The log has the rest. */
const SHOWN = 5;

const text = (details: object, field: string): string | undefined => {
  const value = (details as Record<string, unknown>)[field];
  return typeof value === "string" ? value : undefined;
};

/**
 * Those that were ended, from the log: whether somebody had the key is not known there, nor whether the certificate is out
 * of the apps. Each is called after its key. The fingerprint is known only of one that others went over to.
 */
export const Ended = () => {
  const ended = useList("/audit-log", {}, { kind: "saml_key_ended" }, SHOWN);
  const begun = useList("/audit-log", {}, { kind: "saml_key_activated" });
  if (ended.load.state !== "ready" || ended.load.value.length === 0) return null;
  const prints = new Map(
    (begun.load.state === "ready" ? begun.load.value : []).map(({ details }) => [
      text(details, "key"),
      text(details, "fingerprint"),
    ]),
  );
  return (
    <section className="stack-tight">
      <h2>{words.gone.title}</h2>
      <p>{words.gone.what}</p>
      <ul className="ruled certificate-apps" aria-label={words.gone.list}>
        {ended.load.value.map(({ id, at, details }) => {
          const key = text(details, "key");
          const print = prints.get(key);
          return (
            <li key={id}>
              <p>{words.gone.on(inASentence(at))}</p>
              <p className="certificate">
                <span>
                  {words.gone.name} <code>Hallkeep {key}</code>
                </span>
                {print !== undefined && (
                  <span>
                    {words.fingerprint} <code>{print}</code>
                  </span>
                )}
              </p>
            </li>
          );
        })}
      </ul>
      {ended.more !== undefined && <p>{words.gone.older}</p>}
    </section>
  );
};
