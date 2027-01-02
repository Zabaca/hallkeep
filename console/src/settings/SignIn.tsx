import { useState } from "react";
import { useApi, useOrganization } from "../api/organization.ts";
import { type Read, useRead } from "../api/read.ts";
import { Checks } from "../kit/Form.tsx";
import { ProblemError } from "../lib/problem.ts";
import { SavingForm } from "../save/SavingForm.tsx";
import { useSaving } from "../save/use-saving.ts";
import { Effect } from "./Effect.tsx";
import { OnlyOutside } from "./OnlyOutside.tsx";
import { words as only } from "./OnlyOutside.words.ts";
import { onlyOutside } from "./only-outside.ts";
import { words as text } from "./SignIn.words.ts";
import { ways } from "./summaries.ts";
import { useFileWord } from "./use-file-word.ts";
import { type Method, type Rules, sameWays } from "./usual.ts";
import { words } from "./words.ts";

const NOTES: Record<Method, string> = {
  passkey: text.passkeyNote,
  password: text.passwordNote,
  email_code: text.emailNote,
  outside_login: text.outsideNote,
  outside_login_of_app: text.ofAppNote,
};

/** The ways that count and whether a second step is asked, with what a change does to people. */
export const SignIn = ({ rules, read }: { rules: Rules; read: Read<Rules> }) => {
  const api = useApi();
  const may = useOrganization().may("change_organization");
  const file = useFileWord();
  const mail = useRead("/mail", {});
  const through = mail.load.state === "ready" ? mail.load.value.through : undefined;
  const noMail = through === "nothing";
  // Where a code by mail is not surely sent: with a server of its own, the page is not told of theirs.
  const codeNote = { nothing: text.emailNoMail, own: text.emailOwnMail, installation: undefined };
  const mailUnknown = mail.load.state !== "ready";
  const [refused, setRefused] = useState<string>();
  const saving = useSaving({
    name: "rules.signin",
    read,
    value: rules,
    fields: (it) => ({
      methods: [...it.methods] as readonly string[],
      second_step: it.second_step,
    }),
    send: async (changes, version) => {
      const body = {
        ...(changes.methods === undefined ? {} : { methods: changes.methods as Method[] }),
        ...(changes.second_step === undefined ? {} : { second_step: changes.second_step }),
      };
      setRefused(undefined);
      try {
        return file.heard(await api.patch("/rules", {}, body, { version }));
      } catch (thrown) {
        setRefused(JSON.stringify(body));
        // The API names a field that this form does not have: it is said where it is done.
        if (thrown instanceof ProblemError && thrown.problem.code.startsWith("only_outside_")) {
          const said = { ...thrown.problem, detail: only.useBelow, fix: undefined };
          throw new ProblemError({ ...said, field: "methods" });
        }
        // Said at what was changed: a refusal about who would be shut out names no field.
        if (thrown instanceof ProblemError && thrown.problem.field === undefined) {
          const field = changes.methods === undefined ? "second_step" : "methods";
          throw new ProblemError({ ...thrown.problem, field });
        }
        throw thrown;
      }
    },
  });
  if (!may) return <p>{words.cannot}</p>;

  const methods = saving.field("methods");
  const second = saving.field("second_step");
  const chosen = methods.value as Method[];
  const asked = {
    ...(sameWays(chosen, rules.methods) ? {} : { methods: chosen }),
    ...(second.value === rules.second_step ? {} : { second_step: second.value }),
  };
  // Left alone, another login takes owners to be named, which is done further down.
  const toOnly = onlyOutside(chosen) && !onlyOutside(rules.methods);
  const sentences = ({ methods, second_step }: typeof asked) => {
    const removed = rules.methods.filter((one) => methods !== undefined && !methods.includes(one));
    const added = (methods ?? []).filter((one) => !rules.methods.includes(one));
    const code = added.includes("email_code") && through !== "installation" ? through : undefined;
    const sent = added.filter((one) => one !== "email_code" || code === undefined);
    return {
      stricter: [
        ...(removed.length > 0 ? [text.effect.removed(ways(removed))] : []),
        ...(second_step === true
          ? [
              noMail ? text.effect.secondWithoutMail : text.effect.secondOn,
              ...(mailUnknown ? [text.effect.mailUnknown] : []),
            ]
          : []),
      ],
      signedIn: removed.length > 0 || second_step === true ? [text.effect.atOnce] : [],
      looser: [
        ...(sent.length > 0 ? [text.effect.added(ways(sent))] : []),
        ...(code === undefined ? [] : [text.effect.code[code]]),
        ...(second_step === false ? [text.effect.secondOff] : []),
      ],
    };
  };
  // Another login comes with one that is turned on, and goes with the last. The one of an app is offered only where it
  // was set already.
  const offered: Method[] = [
    "passkey",
    "password",
    "email_code",
    ...(["outside_login", "outside_login_of_app"] as const).filter((one) =>
      rules.methods.includes(one),
    ),
  ];
  return (
    <>
      {rules.set_by_file !== null && <p>{words.byFile(rules.set_by_file)}</p>}
      <SavingForm
        saving={saving}
        label={text.form}
        submit={words.save}
        busy={words.busy}
        labels={{ methods: text.ways, second_step: text.second }}
      >
        <Checks
          name="methods"
          legend={text.ways}
          help={text.waysHelp}
          value={chosen}
          onChange={methods.onChange}
          options={offered.map((id) => {
            const theirs = id === "email_code" && through !== undefined && codeNote[through];
            const note = theirs || NOTES[id];
            return { id, label: text[id], note };
          })}
        />
        {/* One tick: its own words are all the heading that it needs. */}
        <div className="one-tick">
          <Checks
            name="second_step"
            legend={text.secondGroup}
            value={second.value ? ["on"] : []}
            onChange={(value) => second.onChange(value.includes("on"))}
            options={[{ id: "on", label: text.second, note: text.secondNote }]}
          />
        </div>
        {toOnly && <p role="status">{only.useBelow}</p>}
        <Effect
          change={saving.unsaved && !toOnly && Object.keys(asked).length > 0 ? asked : undefined}
          version={read.version}
          refused={refused}
          sentences={sentences}
        />
      </SavingForm>
      {file.word !== undefined && <p role="status">{file.word}</p>}
      {rules.methods.includes("outside_login") && <OnlyOutside rules={rules} read={read} />}
    </>
  );
};
