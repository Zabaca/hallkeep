import {
  createContext,
  type ReactNode,
  useCallback,
  useContext,
  useEffect,
  useId,
  useRef,
  useState,
} from "react";
import { moveFocus } from "../lib/focus.ts";
import { isLeaving } from "../lib/leaving.ts";
import { atField, besides, type Problem } from "../lib/problem.ts";
import { useAction } from "../lib/use-action.ts";
import { type Act, Button, type Tone } from "./Button.tsx";
import { words } from "./Form.words.ts";
import { ProblemView } from "./ProblemView.tsx";
import "./Form.css";

interface FormState {
  problem: Problem | undefined;
  register: (name: string) => () => void;
}

const FormContext = createContext<FormState>({ problem: undefined, register: () => () => {} });

/** The problem of this field, if the form's problem is about it. */
export const useFieldProblem = (name: string): Problem | undefined => {
  const { problem, register } = useContext(FormContext);
  useEffect(() => register(name), [register, name]);
  return problem === undefined ? undefined : atField(problem, name);
};

/**
 * A form and its one way of failing: an error about a field is shown at that field, which
 * gets the focus, even when it sits inside something closed, unless they are in a field again by
 * then; any other is shown above the button. The browser's own bubbles are off, so there is one
 * way to read an error.
 */
export const Form = ({
  label,
  children,
  submit,
  tone = "main",
  unsaved = false,
  problem: given,
  aside,
  advanced,
}: {
  label: string;
  children: ReactNode;
  submit: Act;
  tone?: Tone;
  /** The caller knows the saved values, so it says when what is shown differs from them. */
  unsaved?: boolean;
  /** A problem the caller already has, before anything is sent. */
  problem?: Problem | undefined;
  /** Beside the button, such as "Copy as". */
  aside?: ReactNode;
  /** An `Advanced` part with its fields: below the button, as it is rarely needed. */
  advanced?: ReactNode;
}) => {
  const action = useAction();
  const problem = action.problem ?? given;
  const [fields, setFields] = useState<ReadonlyMap<string, number>>(new Map());
  const form = useRef<HTMLFormElement>(null);

  const register = useCallback((name: string) => {
    const count = (by: number) =>
      setFields((old) => new Map(old).set(name, (old.get(name) ?? 0) + by));
    count(1);
    return () => count(-1);
  }, []);

  useEffect(() => {
    const failed = action.problem;
    if (failed === undefined) return;
    const inputs = form.current?.querySelectorAll<HTMLInputElement>("[name]") ?? [];
    const element = [...inputs].find((input) => atField(failed, input.name) !== undefined);
    if (element === undefined) return;
    for (
      let box = element.closest("details");
      box;
      box = box.parentElement?.closest("details") ?? null
    ) {
      box.open = true;
    }
    moveFocus(element);
  }, [action.problem]);

  useEffect(() => {
    if (!unsaved) return;
    const warn = (event: BeforeUnloadEvent) => {
      if (!isLeaving()) event.preventDefault();
    };
    window.addEventListener("beforeunload", warn);
    return () => window.removeEventListener("beforeunload", warn);
  }, [unsaved]);

  // Once nothing is left unsaved, as after "Put it back", what was said of it is over with it.
  const held = useRef(unsaved);
  const { clear } = action;
  useEffect(() => {
    if (held.current && !unsaved) clear();
    held.current = unsaved;
  }, [unsaved, clear]);

  const shown = [...fields].filter(([, count]) => count > 0).map(([name]) => name);
  const rest = problem === undefined ? undefined : besides(problem, shown);

  return (
    <FormContext value={{ problem, register }}>
      <form
        ref={form}
        className="form"
        aria-label={label}
        noValidate
        onSubmit={(event) => {
          event.preventDefault();
          action.run(submit.action);
        }}
      >
        {children}
        {rest !== undefined && <ProblemView problem={rest} />}
        <div className="buttons">
          <Button type="submit" tone={tone} busy={action.busy} busyLabel={submit.busyLabel}>
            {submit.label}
          </Button>
          {aside}
          <span role="status" className="unsaved">
            {unsaved && !action.busy ? words.unsaved : ""}
          </span>
        </div>
        {advanced}
      </form>
    </FormContext>
  );
};

/** A label, the input, what helps to fill it in, and what is wrong with it. */
export const Field = ({
  name,
  label,
  help,
  value,
  onChange,
  type = "text",
  mono = false,
  autoComplete = "off",
  multiline = false,
  onLeave,
}: {
  name: string;
  label: string;
  help?: string | undefined;
  value: string;
  onChange: (value: string) => void;
  type?: "text" | "email" | "url" | "password" | "date" | "time";
  mono?: boolean;
  autoComplete?: string;
  /** Several lines, such as a list that is pasted. */
  multiline?: boolean;
  /** When they are done with it, for what is looked up by it. */
  onLeave?: (() => void) | undefined;
}) => {
  const id = useId();
  const problem = useFieldProblem(name);
  const described = [help !== undefined && `${id}-help`, problem !== undefined && `${id}-error`]
    .filter(Boolean)
    .join(" ");
  const asked = {
    id,
    name,
    className: mono ? "input mono" : "input",
    value,
    autoComplete,
    "aria-invalid": problem !== undefined || undefined,
    "aria-describedby": described === "" ? undefined : described,
    onBlur: onLeave,
  };
  return (
    <div className="field">
      <label htmlFor={id}>{label}</label>
      {multiline ? (
        <textarea
          {...asked}
          rows={3}
          spellCheck={false}
          autoCapitalize="off"
          onChange={(event) => onChange(event.target.value)}
        />
      ) : (
        <input
          {...asked}
          type={type}
          onChange={(event) => onChange(event.target.value)}
          spellCheck={type === "text" && !mono}
          autoCapitalize={type === "text" && !mono ? undefined : "off"}
        />
      )}
      {problem !== undefined && <ProblemView problem={problem} id={`${id}-error`} />}
      {help !== undefined && (
        <p className="help" id={`${id}-help`}>
          {help}
        </p>
      )}
    </div>
  );
};

export interface Option {
  id: string;
  label: string;
  note?: string | undefined;
  /** Its tick stays as it is. */
  fixed?: boolean;
}

/** Ticking some of a list, such as the groups that may use an app. */
export const Checks = ({
  name,
  legend,
  help,
  options,
  value,
  onChange,
  under = false,
}: {
  name: string;
  legend: string;
  help?: string | undefined;
  /** Each note stands under its label also where there is room beside it. */
  under?: boolean;
  options: Option[];
  value: readonly string[];
  onChange: (value: string[]) => void;
}) => {
  const id = useId();
  const problem = useFieldProblem(name);
  return (
    <fieldset
      className="field"
      aria-describedby={
        [help !== undefined && `${id}-help`, problem !== undefined && `${id}-error`]
          .filter(Boolean)
          .join(" ") || undefined
      }
    >
      <legend>{legend}</legend>
      {help !== undefined && (
        <p className="help" id={`${id}-help`}>
          {help}
        </p>
      )}
      {problem !== undefined && <ProblemView problem={problem} id={`${id}-error`} />}
      <div className="checks">
        {options.map((option) => (
          <label key={option.id} className={under ? "check under" : "check"}>
            <input
              type="checkbox"
              name={name}
              // Where the note stands under it, the note says more of it and is no part of its name.
              aria-labelledby={under ? `${id}-${option.id}` : undefined}
              aria-describedby={
                under && option.note !== undefined ? `${id}-${option.id}-note` : undefined
              }
              checked={value.includes(option.id)}
              disabled={option.fixed}
              aria-invalid={problem !== undefined || undefined}
              onChange={(event) =>
                onChange(
                  event.target.checked
                    ? [...value, option.id]
                    : value.filter((v) => v !== option.id),
                )
              }
            />
            <b id={under ? `${id}-${option.id}` : undefined}>{option.label}</b>
            {option.note !== undefined && (
              <span className="soft" id={under ? `${id}-${option.id}-note` : undefined}>
                {option.note}
              </span>
            )}
          </label>
        ))}
      </div>
    </fieldset>
  );
};
