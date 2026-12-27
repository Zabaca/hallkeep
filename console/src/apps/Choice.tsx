import { useId } from "react";

export interface Option<T extends string> {
  id: T;
  label: string;
}

/** One of a few. The kit has ticks, and this is their sibling for when only one can be. */
export function Choice<T extends string>({
  name,
  legend,
  options,
  value,
  onChange,
  note,
}: {
  name: string;
  legend: string;
  options: Option<T>[];
  value: T;
  onChange: (value: T) => void;
  /** What follows from what is chosen. */
  note?: string | undefined;
}) {
  const id = useId();
  return (
    <fieldset className="field" aria-describedby={note === undefined ? undefined : `${id}-note`}>
      <legend>{legend}</legend>
      <div className="choices">
        {options.map((option) => (
          <label key={option.id} className="choice">
            <input
              type="radio"
              name={name}
              value={option.id}
              checked={value === option.id}
              onChange={() => onChange(option.id)}
            />
            <span>{option.label}</span>
          </label>
        ))}
      </div>
      {note !== undefined && (
        <p className="help" id={`${id}-note`} aria-live="polite">
          {note}
        </p>
      )}
    </fieldset>
  );
}
