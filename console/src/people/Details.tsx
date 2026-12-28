import { useEffect, useRef, useState } from "react";
import type { Answer, Got } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { type Read, readAgain, useRead } from "../api/read.ts";
import { Advanced } from "../kit/Advanced.tsx";
import { ActionButton } from "../kit/Button.tsx";
import { Confirm } from "../kit/Confirm.tsx";
import { CopyAs } from "../kit/CopyAs.tsx";
import { Field } from "../kit/Form.tsx";
import { Values } from "../kit/Values.tsx";
import { moveFocus } from "../lib/focus.ts";
import { ready } from "../lib/load.ts";
import { SavingForm } from "../save/SavingForm.tsx";
import { useKept, useWasKept } from "../save/use-kept.ts";
import { useSaving } from "../save/use-saving.ts";
import { Choose } from "./Choose.tsx";
import { moment } from "./moment.ts";
import { words } from "./Person.words.ts";
import { inReach, ROLES, type Role, rankOf } from "./roles.ts";
import { words as shared } from "./shared.words.ts";
import { toName } from "./to-name.ts";
import "./people.css";

type Person = Answer<"get", "/people/{person}">;
type Changed = Answer<"patch", "/people/{person}">;

const text = words.advanced;

/** What is seldom changed: names, address, role. Closed, and says what is not the usual. */
export const Details = ({ person, read }: { person: Person; read: Read<Person> }) => {
  const organization = useOrganization();
  const reach = inReach(organization.role, person.roles);
  const may = organization.may("manage_people") && reach;
  const unusual = [rankOf(person.roles) > 0, person.external_id !== null].filter(Boolean).length;
  const changed = person.changed;
  const open = useWasKept(`person.${person.id}`, `person.${person.id}.role`);
  const [asked] = useState(() => toName.has(person.id));
  useEffect(() => () => void toName.delete(person.id), [person.id]);
  return (
    <Advanced count={6} unusual={unusual} open={open || asked}>
      {may ? (
        <Naming person={person} read={read} asked={asked} />
      ) : (
        <Values
          label={text.form}
          of={ready([
            { label: text.name, value: person.name },
            { label: text.givenName, value: person.given_name ?? text.none },
            { label: text.familyName, value: person.family_name ?? text.none },
            { label: text.address, value: person.address },
          ])}
        />
      )}
      <Values
        label={text.role}
        of={ready([
          {
            label: text.role,
            value: shared.roles[ROLES[rankOf(person.roles)] ?? "member"],
            unusual: rankOf(person.roles) > 0,
          },
          {
            label: text.outside,
            value: person.external_id ?? text.none,
            unusual: person.external_id !== null,
          },
        ])}
      />
      {person.external_id !== null && <p className="help">{text.outsideHelp}</p>}
      {may && <Roles person={person} />}
      {changed !== null && (
        <p className="soft">{text.changed(moment(changed.at), changed.by.name ?? undefined)}</p>
      )}
      <div className="buttons">
        <CopyAs command={text.copy(person.id)} />
      </div>
    </Advanced>
  );
};

/** Names and address, held to the version, so that nobody writes over another. */
const Naming = ({
  person,
  read,
  asked,
}: {
  person: Person;
  read: Read<Person>;
  asked: boolean;
}) => {
  const api = useApi();
  const box = useRef<HTMLDivElement>(null);
  // Who came here to write them is at the first of the two.
  useEffect(() => {
    if (asked) moveFocus(box.current?.querySelector<HTMLInputElement>('[name="given_name"]'));
  }, [asked]);
  const [note, setNote] = useState<{ detail: string; fix: string }>();
  const mail = useRead("/mail", {});
  const saving = useSaving({
    name: `person.${person.id}`,
    read,
    value: person,
    // An empty field is none, and the API takes it as that.
    fields: (it) => ({
      name: it.name,
      given_name: it.given_name ?? "",
      family_name: it.family_name ?? "",
      address: it.address,
    }),
    send: async (changes, version): Promise<Got<Person>> => {
      const params = { person: person.id };
      const got = await api.patch("/people/{person}", params, changes, { version });
      const { notes, ...rest } = got.value as Changed;
      setNote(notes.find((one) => one.code === "address_to_be_shown"));
      // The answer to a change does not say whether a recovery is under way: kept until read again.
      return { value: { ...rest, recovery: person.recovery }, version: got.version };
    },
  });
  const noServer = mail.load.state === "ready" && mail.load.value.through === "nothing";
  return (
    <div ref={box}>
      <SavingForm
        saving={saving}
        label={text.form}
        submit={text.save}
        busy={text.busy}
        labels={{
          name: text.name,
          given_name: text.givenName,
          family_name: text.familyName,
          address: text.address,
        }}
      >
        <Field {...saving.field("name")} label={text.name} />
        <Field {...saving.field("given_name")} label={text.givenName} />
        <Field {...saving.field("family_name")} label={text.familyName} help={text.partsHelp} />
        <Field
          {...saving.field("address")}
          label={text.address}
          help={text.addressHelp}
          type="email"
        />
      </SavingForm>
      {note !== undefined && (
        <p role="status">
          {note.detail}{" "}
          {noServer || note.fix.includes("hallkeep vouch") ? text.noServer : text.asked}
        </p>
      )}
    </div>
  );
};

/** Roles inside Hallkeep, none above one's own. */
const Roles = ({ person }: { person: Person }) => {
  const api = useApi();
  const organization = useOrganization();
  const mine = ROLES.indexOf(organization.role);
  const has: Role[] = person.roles.filter((role) => role !== "member");
  const may = ROLES.slice(1, mine + 1).filter((role) => !has.includes(role));
  const [chosen, setChosen] = useKept(`person.${person.id}.role`);
  const giving = may.find((role) => role === chosen) ?? may[0];
  /** What is chosen now, also once an answer has come. */
  const choice = useRef(giving);
  choice.current = giving;
  const [lowered, setLowered] = useState<string[]>([]);

  const take = async (role: Role) => {
    const params = { person: person.id, inside_role: role };
    const { value } = await api.remove("/people/{person}/roles/{inside_role}", params);
    setLowered([...new Set(value.keys.map((key) => key.agent.name))]);
    readAgain();
  };

  return (
    <>
      {has.length > 0 && (
        <div className="buttons">
          {has.map((role) => (
            <Confirm
              key={role}
              trigger={words.role.take(role)}
              title={words.role.title(role, person.name)}
              lost={[words.role.lost[role] ?? "", words.role.keys]}
              yes={{
                label: words.role.yes(role),
                busyLabel: words.role.busy,
                action: () => take(role),
              }}
              no={words.role.no}
            />
          ))}
        </div>
      )}
      {lowered.length > 0 && <p role="status">{words.role.lowered(shared.list(lowered))}</p>}
      {giving !== undefined && (
        <div className="stack-tight">
          <Choose
            label={words.role.give}
            help={words.role.can[giving]}
            value={giving}
            onChange={setChosen}
            options={may.map((role) => ({ id: role, label: shared.roles[role] }))}
          />
          <ActionButton
            key={giving}
            label={words.role.giveIt(giving)}
            busyLabel={words.role.giving}
            action={async () => {
              const params = { person: person.id };
              await api.post("/people/{person}/roles", params, { role: giving });
              // Another one that they chose meanwhile stays.
              if (choice.current === giving) setChosen("");
              readAgain();
            }}
          />
        </div>
      )}
    </>
  );
};
