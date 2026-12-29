import { CopyButton } from "../../../kit/CopyButton.tsx";
import { words } from "./Certificate.words.ts";
import type { Key } from "./keys.ts";

/** A certificate as it is put into an app: which one it is, and the two ways to take it there. */
export const OneCertificate = ({ of }: { of: NonNullable<Key["certificate"]> }) => (
  <div className="certificate">
    <p>
      {words.fingerprint} <code>{of.fingerprint}</code>
    </p>
    <p className="certificate-ways">
      <CopyButton text={of.pem} what={words.certificate} />
      <a href={`data:application/x-pem-file,${encodeURIComponent(of.pem)}`} download={words.file}>
        {words.save}
      </a>
    </p>
  </div>
);
