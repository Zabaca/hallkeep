import type { FieldOf } from "../save/use-saving.ts";

/** Something that is so or not, and what follows from it. */
export const Tick = ({
  name,
  label,
  note,
  value,
  onChange,
  under,
}: FieldOf<boolean> & {
  label: string;
  note: string;
  /** Whether the note stands under the label at any width: beside it, in a narrow column, it leaves the label none. */
  under?: boolean;
}) => (
  <label className={under ? "check under" : "check"}>
    <input
      type="checkbox"
      name={name}
      checked={value}
      onChange={(event) => onChange(event.target.checked)}
    />
    <b>{label}</b>
    <span className="soft">{note}</span>
  </label>
);
