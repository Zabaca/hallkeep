import { Component, type ComponentType, lazy, type ReactNode, Suspense } from "react";
import { DeadEnd } from "../frame/States.tsx";
import { Button } from "../kit/Button.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import { ProblemView } from "../kit/ProblemView.tsx";
import { loadAgain } from "../lib/leaving.ts";
import { loading } from "../lib/load.ts";
import { type Problem, ProblemError, toProblem } from "../lib/problem.ts";
import { words } from "./lazily.words.ts";

type Loads<Props> = () => Promise<{ default: ComponentType<Props> }>;

const LOADED_AGAIN = "hallkeep:loaded-again";
/** After so long on the way to another page they are taken to have stayed. */
const STAYED = 10_000;

/**
 * A screen that is loaded when it is opened. After Hallkeep was updated, the files that this page
 * knows of are gone: loading the page again gets the new ones. Once for each file, whose name is in
 * how it is loaded, or it would never end.
 */
const loadOnce =
  <Props,>(load: Loads<Props>): Loads<Props> =>
  async () => {
    // Firefox and Safari drop what is loading as soon as somebody goes to another page. To load this one
    // again then would keep them here.
    let leaves = false;
    const leaving = () => {
      leaves = true;
    };
    window.addEventListener("beforeunload", leaving);
    try {
      return await load();
    } catch {
      if (leaves) {
        await new Promise((resolve) => setTimeout(resolve, STAYED));
        throw new ProblemError(words.missing);
      }
      const file = String(load);
      if (navigator.onLine && sessionStorage.getItem(LOADED_AGAIN) !== file) {
        sessionStorage.setItem(LOADED_AGAIN, file);
        loadAgain();
        return new Promise(() => {});
      }
      throw new ProblemError(words.missing);
    } finally {
      window.removeEventListener("beforeunload", leaving);
    }
  };

const parts = new Map<unknown, unknown>();

const partOf = <Props,>(load: Loads<Props>): ComponentType<Props> => {
  const known = parts.get(load);
  if (known !== undefined) return known as ComponentType<Props>;
  const part = lazy(loadOnce(load) as Loads<unknown>);
  parts.set(load, part);
  return part as unknown as ComponentType<Props>;
};

class Boundary extends Component<
  { children: ReactNode; whole: boolean },
  { problem: Problem | undefined }
> {
  override state = { problem: undefined };
  static getDerivedStateFromError = (thrown: unknown) => ({ problem: toProblem(thrown) });

  override render() {
    const { problem } = this.state as { problem: Problem | undefined };
    if (problem === undefined) return this.props.children;
    const said = <ProblemView problem={problem} />;
    const again = <Button onClick={loadAgain}>{words.again}</Button>;
    if (!this.props.whole) {
      return (
        <div className="stack-tight">
          {said}
          <div className="buttons">{again}</div>
        </div>
      );
    }
    return (
      <DeadEnd title={words.title}>
        {said}
        {again}
      </DeadEnd>
    );
  }
}

/** Shows what is loaded, and what went wrong with it in its place alone. */
export function Lazily<Props extends object>({
  load,
  props,
  what,
  whole = false,
}: {
  load: Loads<Props>;
  props: Props;
  /** Named to a screen reader while it loads. */
  what: string;
  /** Whether it is a page, and not something in one. */
  whole?: boolean;
}) {
  const Part = partOf(load);
  const waiting = (
    <Loaded of={loading} what={what}>
      {() => null}
    </Loaded>
  );
  return (
    <Boundary whole={whole}>
      <Suspense
        fallback={
          whole ? (
            <div className="leaves alone">
              <div className="leaf">{waiting}</div>
            </div>
          ) : (
            waiting
          )
        }
      >
        <Part {...props} />
      </Suspense>
    </Boundary>
  );
}
