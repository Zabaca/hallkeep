import type { FieldOf } from "../save/use-saving.ts";

/** Something that is so or not, and what follows from it. */
export const Tick = ({
  name,
  label,
  note,
  value,
  onChange,
}: FieldOf<boolean> & { label: string; note: string }) => (
  <label className="check under">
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
