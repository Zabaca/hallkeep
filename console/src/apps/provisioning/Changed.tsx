import { words } from "./Accounts.words.ts";

/** What becomes of what the app says of somebody, field by field. */
export const Changed = ({
  of,
}: {
  of: readonly { field: string; from: string | null; to: string }[];
}) =>
  of.length === 0 ? null : (
    <dl className="looked-changes">
      {of.map((one) => (
        <div key={one.field}>
          <dt>{words.fields[one.field] ?? one.field}</dt>
          <dd>
            <bdi>{one.from === null ? one.to : words.becomes(one.from || words.empty, one.to)}</bdi>
          </dd>
        </div>
      ))}
    </dl>
  );
