import type { Problem } from "../lib/problem.ts";
import { goSignIn } from "../session/sign-in.ts";
import { words } from "./ProblemView.words.ts";
import "./ProblemView.css";

/** Every error the console shows: what is wrong, how to fix it, and how to find it again. */
export const ProblemView = ({
  problem,
  onRetry,
  onPutAway,
  id,
}: {
  problem: Problem;
  onRetry?: (() => void) | undefined;
  /** For one that stays until whoever reads it says that they have. */
  onPutAway?: (() => void) | undefined;
  id?: string | undefined;
}) => (
  <div className="problem" role="alert" id={id}>
    <p className="problem-title">{problem.title}</p>
    {problem.detail !== "" && <p>{problem.detail}</p>}
    {/* The rest speaks of what was sent as a whole. This says what is wrong with it. */}
    {problem.faults?.length === 1 && <p>{problem.faults[0]?.detail}</p>}
    {problem.faults !== undefined && problem.faults.length > 1 && (
      <ul className="problem-faults">
        {problem.faults.map((fault) => (
          <li key={fault.field + fault.code}>
            <code>{fault.field}</code>: {fault.detail} <b>{fault.fix}</b>
          </li>
        ))}
      </ul>
    )}
    {problem.fix !== undefined && <p className="problem-fix">{problem.fix}</p>}
    {problem.code === "sign_in_again" && (
      <p>
        <button type="button" className="link-button" onClick={goSignIn}>
          {words.signIn}
        </button>
      </p>
    )}
    {onRetry !== undefined && (
      <p>
        <button type="button" className="link-button" onClick={onRetry}>
          {words.retry}
        </button>
      </p>
    )}
    {onPutAway !== undefined && (
      <p>
        <button type="button" className="link-button" onClick={onPutAway}>
          {words.putAway}
        </button>
      </p>
    )}
    {/* Of something left empty the sentence says all: there is nothing to look up. */}
    {problem.code !== "value_missing" && (
      <p className="problem-code">
        <code>{problem.code}</code>
        {problem.reference !== undefined && <span> {words.reference(problem.reference)}</span>}
      </p>
    )}
  </div>
);
