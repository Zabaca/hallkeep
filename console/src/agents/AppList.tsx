import { Handle } from "../app/Page.tsx";
import type { Key } from "./does.ts";
import "./agents.css";

export type App = NonNullable<Key["apps"]>[number];

/**
 * Apps, each in a line of its own as the thing it is. Whoever runs an app can give it any title, an
 * agent too, so no title stands inside a sentence of Hallkeep's.
 */
export const AppList = ({ of }: { of: readonly App[] }) => (
  <ul className="app-list">
    {of.map((app) => (
      <li key={app.id}>
        <Handle kind="app" id={app.id} name={app.title} />
      </li>
    ))}
  </ul>
);
