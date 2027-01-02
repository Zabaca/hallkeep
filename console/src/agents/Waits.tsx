import { Fragment } from "react";
import { words } from "./Waits.words.ts";
import "./agents.css";

/**
 * Which of an agent's changes wait for a person, closed until it is asked for. With `off`, where waiting
 * is turned off, what waits all the same.
 */
export const Waits = ({ off }: { off: boolean }) => {
  const { title, groups } = off ? words.still : words.all;
  return (
    <details className="other-ways waits">
      <summary>{title}</summary>
      {groups.map(([group, changes]) => (
        <Fragment key={group}>
          <p>
            <b>{group}</b>
          </p>
          <ul>
            {changes.map((one) => (
              <li key={one}>{one}</li>
            ))}
          </ul>
        </Fragment>
      ))}
      <p>{words.more}</p>
    </details>
  );
};
