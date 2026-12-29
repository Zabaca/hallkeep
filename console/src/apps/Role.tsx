import { useId } from "react";
import type { Answer } from "../api/client.ts";
import { useAll } from "../api/read.ts";
import type { Load } from "../lib/load.ts";
import { Choice } from "./Choice.tsx";
import { words } from "./Role.words.ts";

export type AppRole = Answer<"get", "/apps/{app}/roles">["items"][number];

/** More than these are chosen from a list that opens. */
const SIDE_BY_SIDE = 5;

/** The roles that an app knows, of one's own or of another organization that is open here. */
export const useRoles = (app: string): Load<AppRole[]> => useAll("/apps/{app}/roles", { app }).load;

/** As what somebody is let in to an app: one of its roles by its id, or none. Nothing where it has none. */
export const RoleChoice = ({
  of,
  value,
  onChange,
}: {
  of: AppRole[];
  value: string | undefined;
  onChange: (role: string | undefined) => void;
}) => {
  const id = useId();
  if (of.length === 0) return null;
  const options = [
    { id: "", label: words.none },
    ...of.map((role) => ({ id: role.id, label: role.title })),
  ];
  const choose = (chosen: string) => onChange(chosen === "" ? undefined : chosen);
  if (of.length <= SIDE_BY_SIDE) {
    return (
      <Choice
        name={`role-${id}`}
        legend={words.legend}
        options={options}
        value={value ?? ""}
        onChange={choose}
        note={words.note}
      />
    );
  }
  return (
    <div className="field">
      <label htmlFor={id}>{words.legend}</label>
      <select
        id={id}
        className="input"
        value={value ?? ""}
        aria-describedby={`${id}-note`}
        onChange={(event) => choose(event.target.value)}
      >
        {options.map((option) => (
          <option key={option.id} value={option.id}>
            {option.label}
          </option>
        ))}
      </select>
      <p className="help" id={`${id}-note`}>
        {words.note}
      </p>
    </div>
  );
};
