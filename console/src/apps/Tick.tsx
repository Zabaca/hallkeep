import type { FieldOf } from "../save/use-saving.ts";

/** Something that is so or not, and what follows from it. */
export const Tick = ({
  name,
  label,
  note,
  value,
  onChange,
  under = false,
}: FieldOf<boolean> & {
  label: string;
  note: string;
  /** The note stands under the label also where there is room beside it, as one of a few sentences does. */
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
