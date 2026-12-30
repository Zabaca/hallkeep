import { type ReactNode, useEffect, useRef, useState } from "react";
import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { type Read, useRead } from "../api/read.ts";
import { Section, Thing } from "../app/Page.tsx";
import { usePressedAnew } from "../apps/provisioning/use-pressed-anew.ts";
import { ActionButton } from "../kit/Button.tsx";
import { Confirm } from "../kit/Confirm.tsx";
import { Field, Form } from "../kit/Form.tsx";
import { Values } from "../kit/Values.tsx";
import { moveFocus } from "../lib/focus.ts";
import { ready } from "../lib/load.ts";
import { moment, until } from "../people/moment.ts";
import { words as text } from "./Domains.words.ts";
import { domainsNow } from "./summaries.ts";
import { words } from "./words.ts";

type All = Answer<"get", "/domains">;
type Domain = All["items"][number];

/** For how long after its record was last there a domain counts, as the server has it. */
const COUNTS = 72 * 60 * 60 * 1000;

export const Domains = () => {
  const domains = useRead("/domains", {});
  return (
    <Thing
      of={domains.load}
      kind={words.title}
      title={() => words.groups.domains}
      under={domainsNow}
    >
      {(it) => <Inside all={it} read={domains} />}
    </Thing>
  );
};

const Inside = ({ all, read }: { all: All; read: Read<All> }) => {
  const organization = useOrganization();
  const may = organization.may("change_organization");
  // Only a customer of an app has people who come by a domain.
  const app = organization.customerOf?.title;
  return (
    <>
      <p>{text.what}</p>
      {all.items.length === 0 && <p className="soft">{text.none}</p>}
      {all.items.map((one) => (
        <One key={one.domain} one={one} may={may} app={app} read={read} />
      ))}
      {may ? <Add read={read} /> : <p>{words.cannot}</p>}
    </>
  );
};

/** What is known of its record, in a sentence or two. */
const state = (one: Domain): string => {
  const { found, proven, seen_at } = one;
  if (proven && seen_at !== null) {
    if (found === "here") return text.proven(moment(seen_at));
    const last = new Date(new Date(seen_at).getTime() + COUNTS).toISOString();
    const why = found === null ? "" : ` ${text.found[found]}`;
    return `${text.provenUntil(until(last))}${why}`;
  }
  if (found === null) return text.notLooked;
  const why =
    found === "here"
      ? seen_at === null
        ? ""
        : ` ${text.found.here(moment(seen_at))}`
      : ` ${text.found[found]}`;
  return `${text.notProven}${why}`;
};

const One = ({
  one,
  may,
  app,
  read,
}: {
  one: Domain;
  may: boolean;
  app: string | undefined;
  read: Read<All>;
}) => {
  const api = useApi();
  const { domain } = one;
  const first = useRef(one.joins);
  const turned = useRef(false);
  if (one.joins !== first.current) turned.current = true;
  const params = { own_domain: domain };
  const then = async (asked: Promise<unknown>) => {
    try {
      await asked;
    } finally {
      // Also after a refusal: what it was refused for can be news.
      await read.fresh();
    }
  };
  return (
    <Section title={domain}>
      <p role="status">{state(one)}</p>
      {may && !one.proven && <p>{text.set(window.location.host)}</p>}
      <Values
        label={text.record(domain)}
        of={ready([
          { label: text.name, value: one.record.name, exact: true },
          { label: text.value, value: one.record.value, exact: true },
        ])}
      />
      {one.joins && !one.proven && <p>{text.joinsLater}</p>}
      {one.proven && app !== undefined && <p>{text.who(one.joins, domain, app)}</p>}
      {may && !one.joins && one.proven && app === undefined && <p>{text.noCustomer}</p>}
      {may && (
        <>
          <ActionButton
            label={text.check(domain)}
            busyLabel={text.checking}
            action={() => then(api.post("/domains/{own_domain}/check", params, undefined))}
          />
          <Joining key={String(one.joins)} isInPlace={turned.current}>
            {one.joins ? (
              <ActionButton
                label={text.stop(domain)}
                busyLabel={text.stopping}
                action={() => then(api.remove("/domains/{own_domain}/joining", params))}
              />
            ) : (
              one.proven &&
              app !== undefined && (
                <ActionButton
                  label={text.let(domain)}
                  busyLabel={text.letting}
                  action={() => then(api.post("/domains/{own_domain}/joining", params, undefined))}
                />
              )
            )}
          </Joining>
          <div className="buttons">
            <Confirm
              trigger={text.remove(domain)}
              title={text.removeTitle(domain)}
              lost={[text.lost]}
              note={text.stays}
              yes={{
                label: text.remove(domain),
                busyLabel: text.removing,
                action: () => then(api.remove("/domains/{own_domain}", params)),
              }}
              no={text.keep(domain)}
            />
          </div>
        </>
      )}
    </Section>
  );
};

/**
 * The button that turns joining on, or off. Each takes the other's place, so the second click of a double click, or a
 * key that is held, would undo the first.
 */
const Joining = ({ isInPlace, children }: { isInPlace: boolean; children: ReactNode }) => {
  const here = useRef<HTMLDivElement>(null);
  const anew = usePressedAnew(isInPlace, here);
  // Whoever pressed by keyboard stays where they were.
  useEffect(() => {
    if (!isInPlace || document.activeElement !== document.body) return;
    moveFocus(here.current?.querySelector("button"), { preventScroll: true });
  }, [isInPlace]);
  return (
    <div ref={here} {...anew}>
      {children}
    </div>
  );
};

const Add = ({ read }: { read: Read<All> }) => {
  const api = useApi();
  const [domain, setDomain] = useState("");
  return (
    <Section title={text.add}>
      <Form
        label={text.add}
        submit={{
          label: text.addIt,
          busyLabel: text.adding,
          action: async () => {
            await api.post("/domains", {}, { domain });
            setDomain("");
            await read.fresh();
          },
        }}
      >
        <Field
          name="domain"
          label={text.domain}
          help={text.domainHelp}
          value={domain}
          onChange={setDomain}
          mono
        />
      </Form>
    </Section>
  );
};
