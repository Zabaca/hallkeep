// Made-up people and apps for the page of parts. Nothing here is real.
import type { FoundGroup } from "../frame/FindLine.tsx";
import type { Column } from "../kit/DataTable.tsx";
import type { Entry } from "../kit/Log.tsx";
import { Name, type Named } from "../kit/Name.tsx";
import type { Change } from "../kit/Plan.tsx";
import { Becomes, Was } from "../kit/Plan.tsx";
import type { Row } from "../kit/RuledList.tsx";
import type { Step } from "../kit/Steps.tsx";
import type { Value } from "../kit/Values.tsx";
import { type Problem, ProblemError } from "../lib/problem.ts";

/** A moment for every time on the page, so that pictures of it can be compared. */
export const now = new Date("2026-12-23T14:05:00");
const at = (day: number, clock: string) => new Date(`2026-12-${day}T${clock}:00`).toISOString();

export const wait = (ms = 500) => new Promise<void>((resolve) => setTimeout(resolve, ms));

export const failure: Problem = {
  code: "outside_login_taken",
  title: "Riverside Lab is already an outside login",
  detail: "Another admin added it a moment ago.",
  fix: "Load the page again to see it.",
  reference: "7F3A-21",
};

export const fail = async () => {
  await wait(300);
  throw new ProblemError(failure);
};

const handle = (named: Named, onOpen: () => void = () => {}) => <Name {...named} onOpen={onOpen} />;

const ops: Named = { kind: "agent", name: "ops-agent" };
const helper: Named = { kind: "agent", name: "it-helper" };
const mara: Named = { kind: "person", name: "Mara Lindqvist" };
const tom: Named = { kind: "person", name: "Tom Okafor" };
const managers: Named = { kind: "group", name: "Clinic managers" };
const desk: Named = { kind: "group", name: "Front desk" };
const notion: Named = { kind: "app", name: "Notion" };
const grafana: Named = { kind: "app", name: "Grafana" };
const payroll: Named = { kind: "app", name: "Payroll" };
const file: Named = { kind: "file", name: "grafana.toml" };

export const things = { ops, helper, mara, tom, managers, desk, notion, grafana, payroll, file };

export const entries: Entry[] = [
  {
    id: "e5",
    number: 4821,
    at: at(23, "13:20"),
    by: ops,
    sentence: (
      <>
        {handle(ops)} gave {handle(managers)} access to {handle(notion)}
      </>
    ),
    undo: { label: "Undo", busyLabel: "Undoing…", action: () => wait() },
  },
  {
    id: "e4",
    number: 4820,
    at: at(23, "11:05"),
    by: helper,
    sentence: (
      <>
        {handle(helper)} invited 2 people to {handle(desk)}
      </>
    ),
    undo: { label: "Undo", busyLabel: "Undoing…", action: fail },
  },
  {
    id: "e3",
    number: 4819,
    at: at(23, "09:40"),
    by: ops,
    sentence: (
      <>
        {handle(ops)} applied {handle(file)}: where Grafana sends people when they sign out
      </>
    ),
  },
  {
    id: "e2",
    number: 4802,
    at: at(22, "16:12"),
    by: mara,
    sentence: (
      <>
        You added {handle(payroll)} for {handle({ kind: "group", name: "Finance" })}
      </>
    ),
  },
  {
    id: "e1",
    number: 4790,
    at: at(22, "02:00"),
    sentence: "Hallkeep ended 4 sessions nobody had used for 30 days",
  },
];

export const appRows: Row[] = [
  {
    id: "figma",
    kind: "app",
    name: "Figma",
    meta: "Marketing: 3 people",
    state: { tone: "ok", text: "Used yesterday" },
  },
  {
    id: "google",
    kind: "app",
    name: "Google Workspace",
    meta: "Everyone: 41 people",
    state: { tone: "ok", text: "40 signed in today" },
  },
  {
    id: "grafana",
    kind: "app",
    name: "Grafana",
    meta: "Clinic managers, Practice IT, Priya Raman: 23 people",
    state: { tone: "bad", text: "3 turned away today" },
  },
  {
    id: "notion",
    kind: "app",
    name: "Notion",
    meta: "Clinic managers, Front desk: 30 people",
    state: { tone: "ok", text: "19 signed in today" },
  },
  {
    id: "payroll",
    kind: "app",
    name: "Payroll",
    meta: "Finance: 2 people",
    state: { tone: "plain", text: "Not used yet" },
  },
];

export interface Person extends Named {
  id: string;
  groups: string;
  seen: string;
}

const person = (id: string, name: string, groups: string, seen: string): Person => ({
  id,
  kind: "person",
  name,
  groups,
  seen,
});

export const people: Person[] = [
  person("ines", "Ines Aldana", "Front desk", "Today at 08:15"),
  person("jonah", "Jonah Weiss", "Clinic managers", "Today at 08:31"),
  person("lucy", "Lucy Ferrand", "Finance", "On Monday"),
  person("mara", "Mara Lindqvist", "Clinic managers, admin", "Today at 07:58"),
  person("priya", "Priya Raman", "Front desk, Marketing", "Today at 08:47"),
  person("sade", "Sade Bello", "Front desk", "Invited, not joined yet"),
];

export const columns: Column<Person>[] = [
  { id: "groups", head: "Groups", cell: (p) => p.groups },
  { id: "seen", head: "Last sign-in", cell: (p) => p.seen },
];

export const values: Value[] = [
  { label: "client_id", value: "grafana-7c1e", exact: true },
  { label: "client_secret", value: null, note: "Set on 9 December, and never shown again" },
  { label: "auth_url", value: "https://login.example.com/authorize", exact: true },
  { label: "token_url", value: "https://login.example.com/token", exact: true },
];

export const settings: Value[] = [
  { label: "Connection", value: "OIDC" },
  { label: "What it is told", value: "Name, email and groups" },
  { label: "How long a sign-in lasts", value: "30 days", unusual: true },
];

export const changes: Change[] = [
  {
    id: "1",
    kind: "add",
    sentence: (
      <>
        Add <b>Vaultwarden</b>, open to <b>Practice IT</b>.
      </>
    ),
    effect: "A place to keep shared passwords, at vault.example.com.",
    gains: "4 people get Vaultwarden.",
  },
  {
    id: "2",
    kind: "change",
    sentence: (
      <>
        A sign-in to <b>Paperless</b> lasts <Was>30 days</Was> <Becomes>12 hours</Becomes>.
      </>
    ),
    effect: "22 people will sign in to Paperless about once a day, not once a month.",
  },
  {
    id: "3",
    kind: "remove",
    sentence: (
      <>
        <b>Nextcloud</b> is open to <Was>Clinic managers and</Was> Practice IT.
      </>
    ),
    effect: "9 of them used it this week. Their files stay where they are.",
    loses: "14 people lose Nextcloud.",
  },
];

export const steps: Step[] = [
  {
    id: "1",
    state: "ok",
    text: "Grafana sent you to Hallkeep",
    sent: "GET /authorize?client_id=grafana-7c1e&response_type=code&scope=openid+email",
    received: "302 to the sign-in page",
  },
  { id: "2", state: "ok", text: "You signed in with a passkey" },
  {
    id: "3",
    state: "stopped",
    text: "Hallkeep checked the address to send you back to",
    sent: "redirect_uri=https://grafana.example.com:3000/login/generic_oauth",
    received: "400 redirect_uri_not_allowed",
    problem: {
      code: "redirect_uri_not_allowed",
      title: "Grafana sent the wrong address",
      detail: "It asked to get you back at an address that is not on its list.",
      fix: "Allow the address with :3000, or set root_url in Grafana.",
      reference: "7F3A-20",
    },
  },
  { id: "4", state: "not", text: "Grafana lets you in" },
];

export const running: Step[] = [
  { id: "1", state: "ok", text: "Grafana sent you to Hallkeep" },
  { id: "2", state: "running", text: "Waiting for you to sign in" },
];

export const sent = {
  label: "Grafana sent",
  address: "https://grafana.example.com:3000/login/generic_oauth",
};
export const allowed = {
  label: "Its list allows",
  address: "https://grafana.example.com/login/generic_oauth",
};

/** What a caller of the line does: match words in names and offer the jobs. */
export const find = (query: string): FoundGroup[] => {
  const q = query.trim().toLowerCase();
  if (q === "") {
    return [
      {
        title: "Often wanted",
        items: [
          { id: "add-app", kind: "job", title: "Add an app" },
          { id: "add-person", kind: "job", title: "Add a person" },
          { id: "leaving", kind: "job", title: "Someone is leaving" },
        ],
      },
    ];
  }
  const names = [
    { id: "priya", kind: "person", title: "Priya Raman", note: "Person" },
    { id: "managers", kind: "group", title: "Clinic managers", note: "Group" },
    { id: "grafana", kind: "app", title: "Grafana", note: "App" },
    { id: "ops", kind: "agent", title: "ops-agent", note: "Agent" },
    { id: "toml", kind: "file", title: "grafana.toml", note: "File" },
  ] as const;
  const words = q.split(/\s+/).filter((w) => w.length > 2);
  const hit = names.filter((n) =>
    words.some((w) =>
      n.title
        .toLowerCase()
        .split(/[ .-]/)
        .some((part) => part.startsWith(w)),
    ),
  );
  const give = /\b(give|let|allow)\b/.test(q) && hit.some((h) => h.id === "priya");
  return [
    {
      title: "Understood as",
      items: give
        ? [
            {
              id: "give",
              kind: "job" as const,
              title: "Give Priya Raman access to Grafana",
              detail: "First shows what would change. Nothing happens before you confirm.",
            },
          ]
        : [],
    },
    { title: "Called that", items: [...hit] },
  ];
};
