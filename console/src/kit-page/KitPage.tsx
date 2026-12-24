// Every part in every state. Development only; the browser tests walk it.
import { type ReactNode, useEffect, useState } from "react";
import { FindLine } from "../frame/FindLine.tsx";
import { Frame } from "../frame/Frame.tsx";
import { NotAllowed, NotFound, Offline } from "../frame/States.tsx";
import { Addresses } from "../kit/Addresses.tsx";
import { Advanced } from "../kit/Advanced.tsx";
import { ActionButton, Button } from "../kit/Button.tsx";
import { Confirm } from "../kit/Confirm.tsx";
import { CopyAs } from "../kit/CopyAs.tsx";
import { DataTable } from "../kit/DataTable.tsx";
import { Checks, Field, Form } from "../kit/Form.tsx";
import { Log } from "../kit/Log.tsx";
import { Name } from "../kit/Name.tsx";
import { Plan } from "../kit/Plan.tsx";
import { ProblemView } from "../kit/ProblemView.tsx";
import { Requests } from "../kit/Requests.tsx";
import { RuledList } from "../kit/RuledList.tsx";
import { SecretOnce } from "../kit/SecretOnce.tsx";
import { Steps } from "../kit/Steps.tsx";
import { Values } from "../kit/Values.tsx";
import { When } from "../kit/When.tsx";
import { type Load, loading, ready } from "../lib/load.ts";
import { ProblemError } from "../lib/problem.ts";
import { accentFor } from "../theme/accent.ts";
import { AddingWithSecret, KeysView } from "./Adding.tsx";
import * as sample from "./sample.tsx";
import { AppsView, HomeView, PeopleView, useAsks } from "./Views.tsx";
import "../frame/Beside.css";
import "../kit/Waiting.css";
import "./kit-page.css";

const sections = [
  "names",
  "buttons",
  "requests",
  "log",
  "list",
  "table",
  "form",
  "advanced",
  "values",
  "secret",
  "addresses",
  "plan",
  "steps",
  "confirm",
  "times",
  "errors",
  "states",
  "colour",
] as const;

const Part = ({
  id,
  title,
  children,
}: {
  id: (typeof sections)[number];
  title: string;
  children: ReactNode;
}) => (
  <section id={id} className="part" aria-labelledby={`${id}-title`}>
    <h2 id={`${id}-title`}>{title}</h2>
    {children}
  </section>
);

const Case = ({ title, children }: { title: string; children: ReactNode }) => (
  <div className="case">
    <h3>{title}</h3>
    {children}
  </div>
);

/** A data part while loading, with nothing, and when it failed. */
const Unready = ({ part }: { part: (of: Load<never[]>) => ReactNode }) => (
  <div className="cases">
    <Case title="Loading">{part(loading)}</Case>
    <Case title="Empty">{part(ready([]))}</Case>
    <Case title="Failed">
      {part({ state: "failed", problem: sample.failure, retry: () => {} })}
    </Case>
  </div>
);

const TryForm = () => {
  const [name, setName] = useState("Grafana");
  const [address, setAddress] = useState("grafana.example.com");
  const [groups, setGroups] = useState<string[]>(["managers"]);
  const [logout, setLogout] = useState("");
  const [saved, setSaved] = useState({ name: "Grafana", address: "grafana.example.com" });
  return (
    <Form
      label="Add Grafana"
      unsaved={name !== saved.name || address !== saved.address}
      aside={
        <CopyAs command="hallkeep app add grafana" file={'[app.grafana]\ntemplate = "grafana"'} />
      }
      advanced={
        <Advanced count={1}>
          <Field
            name="logout"
            label="Where Grafana sends people when they sign out"
            value={logout}
            onChange={setLogout}
            mono
          />
        </Advanced>
      }
      submit={{
        label: "Add Grafana for 18 people",
        busyLabel: "Adding Grafana…",
        action: async () => {
          await sample.wait();
          const wrong = (code: string, field: string, title: string, fix: string) => {
            throw new ProblemError({ code, field, title, detail: "", fix });
          };
          if (!address.startsWith("https://")) {
            wrong(
              "address_not_https",
              "address",
              "This address is not https",
              "Start it with https://",
            );
          }
          if (groups.length === 0) wrong("nobody", "groups", "Nobody is chosen", "Choose a group.");
          if (logout === "no") {
            wrong("logout_bad", "logout", "That is not an address", "Leave it empty, or give one.");
          }
          if (name === "Taken") {
            throw new ProblemError({
              code: "name_taken",
              title: "There is an app of that name",
              detail: "Names are how commands and files tell apps apart.",
              fix: "Give it another name.",
              reference: "7F3A-22",
            });
          }
          setSaved({ name, address });
        },
      }}
    >
      <Field name="name" label="Name" value={name} onChange={setName} />
      <Field
        name="address"
        label="Grafana's address"
        help="What people type to open it."
        value={address}
        onChange={setAddress}
        type="url"
      />
      <Checks
        name="groups"
        legend="Who can use it"
        help="Nobody can until you choose."
        value={groups}
        onChange={setGroups}
        options={[
          { id: "managers", label: "Clinic managers", note: "18 people" },
          { id: "it", label: "Practice IT", note: "4 people" },
          { id: "desk", label: "Front desk", note: "12 people" },
        ]}
      />
    </Form>
  );
};

const Colour = () => {
  const [colour, setColour] = useState("#2f6fdb");
  const accent = accentFor(colour);
  return (
    <div className="stack-tight">
      <Form
        label="Your colour"
        problem={accent.ok ? undefined : accent.problem}
        submit={{ label: "Use this colour", busyLabel: "Saving…", action: () => sample.wait() }}
      >
        <Field
          name="colour"
          label="The colour that means this waits for you"
          value={colour}
          onChange={setColour}
          mono
        />
      </Form>
      {accent.ok && (
        <div className="waiting slab" style={accent.properties as object} data-testid="swatch">
          <h3 className="swatch-title">One thing waits for your yes</h3>
          <p>Text on your colour, chosen so that it can be read.</p>
          <div className="buttons">
            <Button tone="main">Yes, allow it</Button>
            <Button>No</Button>
          </div>
        </div>
      )}
    </div>
  );
};

const Parts = () => {
  const { asks } = useAsks();
  const waiting = asks[0];
  return (
    <div className="leaves alone">
      <div className="leaf kit">
        <h1>The parts</h1>
        <p>Every part of the console, in every state. Made-up names, no server.</p>
        <nav className="kit-index" aria-label="Parts">
          {sections.map((id) => (
            <a key={id} href={`#${id}`}>
              {id}
            </a>
          ))}
        </nav>

        <Part id="names" title="Marks and names">
          <ul className="kit-row">
            {(["person", "agent", "group", "app", "file"] as const).map((kind, i) => (
              <li key={kind}>
                <Name
                  kind={kind}
                  name={
                    ["Mara Lindqvist", "ops-agent", "Front desk", "Notion", "grafana.toml"][i] ?? ""
                  }
                />
              </li>
            ))}
            <li>
              <Name {...sample.things.tom} onOpen={() => {}} />
            </li>
            <li>
              <Name {...sample.things.grafana} onOpen={() => {}} expanded />
            </li>
          </ul>
        </Part>

        <Part id="buttons" title="Buttons that say what they do">
          <div className="buttons">
            <Button tone="go">Fix the address</Button>
            <Button tone="main">Add a person</Button>
            <Button>Test sign-in</Button>
            <Button tone="danger">End Tom's membership</Button>
            <Button aria-disabled>Apply all 3 changes</Button>
            <Button tone="main" busy busyLabel="Adding Grafana…">
              Add Grafana
            </Button>
          </div>
          <div className="cases">
            <Case title="Waits, then succeeds">
              <ActionButton
                label="Send the invitation"
                busyLabel="Sending…"
                action={() => sample.wait()}
              />
            </Case>
            <Case title="Waits, then fails">
              <ActionButton label="Add Riverside Lab" busyLabel="Adding…" action={sample.fail} />
            </Case>
          </div>
        </Part>

        <Part id="requests" title="Requests that wait for a yes">
          <Requests of={ready(asks)} now={sample.now} />
          <Case title="Answered">
            {waiting !== undefined && (
              <Requests
                now={sample.now}
                of={ready([
                  {
                    ...waiting,
                    id: "answered",
                    answer: {
                      said: "yes",
                      outcome: "Tom Okafor is an admin.",
                      by: "Mara Lindqvist",
                      at: sample.entries[0]?.at ?? "",
                    },
                  },
                ])}
              />
            )}
          </Case>
          <Unready part={(of) => <Requests of={of} />} />
        </Part>

        <Part id="log" title="The audit log">
          <Log of={ready(sample.entries)} now={sample.now} />
          <Unready part={(of) => <Log of={of} />} />
        </Part>

        <Part id="list" title="A ruled list">
          <RuledList
            label="Apps"
            of={ready(sample.appRows)}
            empty={{ title: "No apps yet" }}
            onOpen={() => {}}
          />
          <Unready
            part={(of) => (
              <RuledList
                label="Apps with nothing"
                of={of}
                empty={{ title: "No apps yet", children: "Add the first one." }}
              />
            )}
          />
        </Part>

        <Part id="table" title="A table">
          <DataTable
            label="People"
            head="Name"
            columns={sample.columns}
            of={ready(sample.people)}
            empty={{ title: "Nobody yet" }}
            onOpen={() => {}}
          />
          <Unready
            part={(of) => (
              <DataTable
                label="People with nothing"
                head="Name"
                columns={sample.columns}
                of={of}
                empty={{ title: "Nobody in this group" }}
              />
            )}
          />
        </Part>

        <Part id="form" title="A form">
          <TryForm />
        </Part>

        <Part id="advanced" title="Advanced">
          <Advanced count={6}>
            <Values label="Settings left as they are" of={ready(sample.settings.slice(0, 2))} />
          </Advanced>
          <Advanced count={3} unusual={1}>
            <Values label="Settings with one changed" of={ready(sample.settings)} />
          </Advanced>
        </Part>

        <Part id="values" title="Values to copy">
          <Values label="What Grafana needs" of={ready(sample.values)} />
          <Unready part={(of) => <Values label="Values with nothing" of={of} />} />
        </Part>

        <Part id="secret" title="A secret, shown once">
          <SecretOnce
            label="secret for Grafana"
            value="example-secret-9fK2-0Ol1-Iq7v-not-a-real-one"
          />
          <Case title="Adding something that has one. Call it “lost” to lose the answer">
            <AddingWithSecret />
          </Case>
        </Part>

        <Part id="addresses" title="Two addresses compared">
          <Addresses sent={sample.sent} allowed={sample.allowed} />
          <Addresses
            sent={{ label: "Sent", address: "http://graphana.example.com/login/?next=a" }}
            allowed={{ label: "Allowed", address: "https://grafana.example.com/login" }}
          />
          <Addresses
            sent={{ label: "Sent", address: sample.allowed.address }}
            allowed={{ label: "Allowed", address: sample.allowed.address }}
          />
        </Part>

        <Part id="plan" title="A plan, as corrections">
          <Plan
            of={ready(sample.changes)}
            apply={{
              label: "Apply all 3 changes",
              busyLabel: "Applying…",
              action: () => sample.wait(),
            }}
            refuse={{ label: "Refuse the plan", busyLabel: "Refusing…", action: sample.fail }}
          />
          <Unready
            part={(of) => (
              <Plan
                of={of}
                apply={{ label: "Apply", busyLabel: "Applying…", action: () => {} }}
                refuse={{ label: "Refuse", busyLabel: "Refusing…", action: () => {} }}
              />
            )}
          />
        </Part>

        <Part id="steps" title="A test sign-in">
          <Steps of={ready(sample.steps)} />
          <Case title="Under way">
            <Steps of={ready(sample.running)} />
          </Case>
          <Unready part={(of) => <Steps of={of} />} />
        </Part>

        <Part id="confirm" title="Confirmation">
          <div className="buttons">
            <Confirm
              trigger="Remove Notion"
              title="Remove Notion?"
              lost={["30 people can no longer sign in to it.", "Its secret stops working."]}
              yes={{
                label: "Yes, remove Notion",
                busyLabel: "Removing…",
                action: () => sample.wait(),
              }}
              no="Keep Notion"
            />
            <Confirm
              trigger="End Tom's membership"
              title="End Tom Okafor's membership?"
              lost={["Tom is signed out everywhere.", "Tom can no longer open 7 apps."]}
              yes={{ label: "Yes, end it", busyLabel: "Ending…", action: sample.fail }}
              no="Keep Tom"
            />
          </div>
        </Part>

        <Part id="times" title="Times">
          <ul className="kit-row">
            {[
              "2026-12-23T13:20:05",
              "2026-12-22T16:12:00",
              "2026-12-19T09:00:00",
              "2026-03-04T09:00:00",
            ].map((time) => (
              <li key={time}>
                <When at={new Date(time).toISOString()} now={sample.now} />
              </li>
            ))}
          </ul>
        </Part>

        <Part id="errors" title="Errors">
          <ProblemView problem={sample.failure} onRetry={() => {}} />
        </Part>

        <Part id="states" title="Dead ends">
          <ul className="kit-row">
            {["not-found", "not-allowed", "offline", "home", "apps", "people"].map((view) => (
              <li key={view}>
                <a href={`/kit?view=${view}`}>{view}</a>
              </li>
            ))}
          </ul>
        </Part>

        <Part id="colour" title="An organization's colour">
          <Colour />
        </Part>
      </div>
    </div>
  );
};

const places = ["Home", "Apps", "People", "Groups", "Agents and keys", "Audit log"].map(
  (title) => ({
    title,
    href: `/kit?view=${title.toLowerCase().replaceAll(" ", "-")}`,
  }),
);

const views: Record<string, { current?: string; page: () => ReactNode }> = {
  parts: { page: () => <Parts /> },
  home: { current: "Home", page: () => <HomeView /> },
  apps: { current: "Apps", page: () => <AppsView /> },
  people: { current: "People", page: () => <PeopleView /> },
  keys: { current: "Agents and keys", page: () => <KeysView /> },
  "not-found": { page: () => <NotFound home="/kit?view=home" /> },
  "not-allowed": { page: () => <NotAllowed organization="Northwind Dental" /> },
  offline: { current: "Apps", page: () => <Offline onRetry={() => {}} /> },
};

const Line = () => {
  const [query, setQuery] = useState("");
  const [chosen, setChosen] = useState("");
  const state = new URLSearchParams(window.location.search).get("line");
  const results: Load<ReturnType<typeof sample.find>> =
    state === "loading"
      ? loading
      : state === "failed"
        ? { state: "failed", problem: sample.failure }
        : ready(sample.find(query));
  return (
    <>
      <FindLine
        query={query}
        onQuery={setQuery}
        results={results}
        onChoose={(found) => setChosen(found.title)}
      />
      <p className="visually-hidden" role="status" data-testid="chosen">
        {chosen}
      </p>
    </>
  );
};

export const KitPage = () => {
  const params = new URLSearchParams(window.location.search);
  const view = views[params.get("view") ?? "parts"] ?? views["parts"];
  const [theme, setTheme] = useState(params.get("theme") ?? "system");

  useEffect(() => {
    if (theme === "system") delete document.documentElement.dataset["theme"];
    else document.documentElement.dataset["theme"] = theme;
  }, [theme]);

  return (
    <Frame
      organization="Northwind Dental"
      me="Mara Lindqvist"
      home="/kit?view=home"
      bar={places.slice(0, 3)}
      more={places.slice(3)}
      current={places.find((place) => place.title === view?.current)?.href}
      find={<Line />}
    >
      {view?.page()}
      {(params.get("view") ?? "parts") === "parts" && (
        <fieldset className="theme">
          <legend className="visually-hidden">Theme</legend>
          {["system", "light", "dark"].map((value) => (
            <label key={value}>
              <input
                type="radio"
                name="theme"
                value={value}
                checked={theme === value}
                onChange={() => setTheme(value)}
              />
              <span>{value}</span>
            </label>
          ))}
        </fieldset>
      )}
    </Frame>
  );
};
