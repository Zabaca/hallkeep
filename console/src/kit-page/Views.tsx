// Whole screens made of the parts, to hold against the design's screenshots.
import { useState } from "react";
import { Beside, Leaves } from "../frame/Beside.tsx";
import { useOpen } from "../frame/use-open.ts";
import { Addresses } from "../kit/Addresses.tsx";
import { Advanced } from "../kit/Advanced.tsx";
import { ActionButton, Button } from "../kit/Button.tsx";
import { Confirm } from "../kit/Confirm.tsx";
import { CopyAs } from "../kit/CopyAs.tsx";
import { DataTable } from "../kit/DataTable.tsx";
import { Log } from "../kit/Log.tsx";
import { Name } from "../kit/Name.tsx";
import { type Answer, type Ask, Requests } from "../kit/Requests.tsx";
import { words as requestWords } from "../kit/Requests.words.ts";
import { RuledList } from "../kit/RuledList.tsx";
import { Values } from "../kit/Values.tsx";
import { loading, ready } from "../lib/load.ts";
import * as sample from "./sample.tsx";

export const useAsks = () => {
  const [answers, setAnswers] = useState<Record<string, Answer>>({});
  const answer = (id: string, said: "yes" | "no", outcome: string) => async () => {
    await sample.wait();
    setAnswers((old) => ({
      ...old,
      [id]: {
        said,
        outcome,
        by: "Mara Lindqvist",
        at: sample.now.toISOString(),
        undo: {
          label: "Undo",
          busyLabel: "Undoing…",
          action: async () => {
            await sample.wait();
            setAnswers(({ [id]: _, ...rest }) => rest);
          },
        },
      },
    }));
  };
  const { ops, helper, tom } = sample.things;
  const asks: Ask[] = [
    {
      id: "admin",
      sentence: (
        <>
          <Name {...ops} onOpen={() => {}} /> asks to make <Name {...tom} onOpen={() => {}} /> an
          admin
        </>
      ),
      consequence: "Tom could then change every app, person and setting, and make other admins.",
      reason: "Tom takes over the practice's IT in January.",
      choice: {
        yes: {
          label: "Yes, make Tom an admin",
          busyLabel: "Making Tom an admin…",
          action: answer("admin", "yes", "Tom Okafor is an admin."),
        },
        no: {
          label: "No",
          busyLabel: "Refusing…",
          action: answer("admin", "no", "Tom Okafor stays as they were."),
        },
      },
      copy: { command: "hallkeep approval yes 31" },
    },
    {
      id: "login",
      sentence: (
        <>
          <Name {...helper} onOpen={() => {}} /> asks to add an outside login, Riverside Lab
        </>
      ),
      consequence:
        "People there could then sign in here with their own company's login. They could open nothing until you choose apps for them.",
      choice: {
        yes: { label: "Yes, add it", busyLabel: "Adding…", action: sample.fail },
        no: {
          label: "No",
          busyLabel: "Refusing…",
          action: answer("login", "no", "Riverside Lab was not added."),
        },
      },
      copy: { command: "hallkeep approval yes 32" },
    },
    {
      id: "plan",
      sentence: (
        <>
          <Name {...ops} onOpen={() => {}} /> has a plan for{" "}
          <Name kind="group" name="Riverside clinic" onOpen={() => {}} />: 3 changes to read
          together
        </>
      ),
      choice: { read: "Read the plan", onRead: () => {} },
    },
  ].map((ask): Ask => ({ ...ask, choice: ask.choice as Ask["choice"], answer: answers[ask.id] }));
  return { asks, waiting: asks.filter((a) => a.answer === undefined).length };
};

export const HomeView = () => {
  const { asks, waiting } = useAsks();
  return (
    <Leaves
      left={
        <>
          <h1 aria-live="polite">{requestWords.title(waiting)}</h1>
          <div style={{ marginBlockStart: "2rem" }}>
            <Requests of={ready(asks)} now={sample.now} />
          </div>
        </>
      }
      right={
        <>
          <h2 style={{ marginBlockEnd: "1rem" }}>What was done</h2>
          <Log of={ready(sample.entries)} now={sample.now} compact />
        </>
      }
    />
  );
};

const Grafana = () => (
  <div className="stack">
    <div>
      <h1>Grafana</h1>
      <p className="soft">grafana.example.com</p>
    </div>
    <section className="stack-tight">
      <header className="section-head">
        <h2>Is it working?</h2>
        <CopyAs command="hallkeep audit --app grafana --refused" />
      </header>
      <p>
        <b className="bad">Not for everyone.</b> 3 people were turned away today: Grafana sent them
        back to an address that is not on its list.
      </p>
      <Addresses sent={sample.sent} allowed={sample.allowed} />
      <div className="buttons">
        <ActionButton
          tone="go"
          label="Allow the address with :3000"
          busyLabel="Allowing…"
          action={() => sample.wait()}
        />
        <Button>Test sign-in</Button>
      </div>
    </section>
    <section className="stack-tight">
      <h2>What Grafana needs from us</h2>
      <Values label="What Grafana needs from us" of={ready(sample.values)} />
    </section>
    <Advanced count={sample.settings.length} unusual={1}>
      <Values label="Advanced settings of Grafana" of={ready(sample.settings)} />
      <div className="buttons">
        <Button>Change these</Button>
        <Confirm
          trigger="Remove Grafana"
          title="Remove Grafana?"
          lost={[
            "23 people can no longer sign in to it.",
            "Its secret stops working.",
            "Its place in grafana.toml is taken out.",
          ]}
          yes={{
            label: "Yes, remove Grafana",
            busyLabel: "Removing…",
            action: () => sample.wait(),
          }}
          no="Keep Grafana"
        />
      </div>
    </Advanced>
  </div>
);

export const AppsView = () => {
  const { open, show, close } = useOpen();
  const app = sample.appRows.find((a) => a.id === open);
  return (
    <Beside
      open={app?.id}
      label={app?.name ?? ""}
      back="Apps"
      onClose={close}
      list={
        <div className="stack-tight">
          <header className="section-head">
            <h1>Apps</h1>
            <Button>Add an app</Button>
          </header>
          <RuledList
            label="Apps"
            of={ready(sample.appRows)}
            empty={{ title: "No apps yet" }}
            selected={app?.id}
            onOpen={show}
          />
        </div>
      }
    >
      {app?.id === "grafana" ? (
        <Grafana />
      ) : (
        <div className="stack">
          <h1>{app?.name}</h1>
          <p>{app?.meta}</p>
          <Values label="What it needs from us" of={loading} />
        </div>
      )}
    </Beside>
  );
};

export const PeopleView = () => {
  const { open, show, close } = useOpen();
  const person = sample.people.find((p) => p.id === open);
  return (
    <Beside
      open={person?.id}
      label={person?.name ?? ""}
      back="People"
      onClose={close}
      list={
        <div className="stack-tight">
          <header className="section-head">
            <div>
              <h1>6 people</h1>
              <p>One invitation is still open.</p>
            </div>
            <Button tone="main">Add a person</Button>
          </header>
          <DataTable
            label="People"
            head="Name"
            columns={sample.columns}
            of={ready(sample.people)}
            empty={{ title: "Nobody yet" }}
            selected={person?.id}
            onOpen={show}
          />
        </div>
      }
    >
      <div className="stack">
        <h1>{person?.name}</h1>
        <p>In {person?.groups}.</p>
      </div>
    </Beside>
  );
};
