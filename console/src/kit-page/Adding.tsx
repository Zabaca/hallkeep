import { type Organization, OrganizationContext } from "../api/organization.ts";
import { Field } from "../kit/Form.tsx";
import { ProblemError } from "../lib/problem.ts";
import { words as problems } from "../lib/problem.words.ts";
import { SavingForm } from "../save/SavingForm.tsx";
import { useAdding } from "../save/use-saving.ts";

const organization: Organization = {
  id: "northwind",
  name: "northwind-dental",
  title: "Northwind Dental",
  caller: { id: "mara", name: "Mara Lindqvist" },
  role: "owner",
  may: () => true,
};

/** What was made, by what each try was sent with: as the API keeps it. */
const made = new Map<string, { name: string }>();

/** Adds a key whose first answer is lost on the way, and then has no secret when it is repeated. */
const Adding = () => {
  const adding = useAdding({
    name: "kit-key",
    empty: { name: "" },
    send: async ({ name }, once) => {
      const known = made.get(once);
      if (known !== undefined) return { value: { ...known, secret: null as string | null } };
      made.set(once, { name });
      if (name === "lost") throw new ProblemError(problems.maybeMade);
      return { value: { name, secret: `example-key-for-${name}` as string | null } };
    },
    onMade: () => {},
    secret: {
      label: "key",
      of: ({ secret }) => secret,
      another: async (key) => ({ ...key, secret: `example-second-key-for-${key.name}` }),
    },
  });
  return (
    <SavingForm
      saving={adding}
      label="A key for an agent"
      submit="Make the key"
      busy="Making…"
      labels={{ name: "What the key is for" }}
    >
      <Field {...adding.field("name")} label="What the key is for" />
    </SavingForm>
  );
};

export const AddingWithSecret = () => (
  <OrganizationContext value={organization}>
    <Adding />
  </OrganizationContext>
);
