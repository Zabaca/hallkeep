// Notes: a small tool that several customers use, each with notes of their own. It signs people in with
// Hallkeep, and shows what an app with customers has to do for that:
//
// - every address names the organization, and the session is asked for at that one (`at` below);
// - everything that is kept is kept by the organization (notes.ts);
// - the role is looked at where something is done, and not only where the button is drawn;
// - whoever writes notes can invite a colleague to read them (invite.ts);
// - whoever is new signs up from the first page, and starts with an organization of their own.

import { createHallkeep, HallkeepError, memoryStore } from "@hallkeep/js";
import { invite } from "./invite.ts";
import * as notes from "./notes.ts";
import { board, front, mayNot, page, search, told } from "./pages.ts";

function setting(name: string): string {
  const value = process.env[name];
  if (!value) throw new Error(`${name} is not set. examples/app/try sets all of them.`);
  return value;
}

const issuer = setting("HALLKEEP_ISSUER");
const url = setting("NOTES_URL");

const hallkeep = createHallkeep({
  issuer,
  clientId: setting("NOTES_CLIENT_ID"),
  clientSecret: setting("NOTES_CLIENT_SECRET"),
  url,
  secret: setting("NOTES_SECRET"),
  store: memoryStore(), // one process: a restart signs everybody out
  roles: ["editor"], // whoever has the app without it reads
});

/** Notes' own key at Hallkeep. It is in no page, no log and no answer. */
const atHallkeep = { app: setting("NOTES_AT_HALLKEEP"), key: setting("NOTES_KEY") };

const show = (title: string, body: Parameters<typeof page>[2], status?: number) => page(issuer, title, body, status);
const go = (to: string) => new Response(null, { status: 303, headers: { location: to, "cache-control": "no-store" } });

// The one page that is made in the browser (search.tsx), put together once when Notes starts.
const made = await Bun.build({ entrypoints: [`${import.meta.dir}/search.tsx`], target: "browser", minify: true, define: { "process.env.NODE_ENV": '"production"' } });
const script = await made.outputs[0]!.text();
const back = await Bun.file(`${import.meta.dir}/back.js`).text();
const javascript = (text: string) => new Response(text, { headers: { "content-type": "text/javascript; charset=utf-8" } });

/** The cookie does not come with another site's form. This turns away one of a sister host too. */
function isFromHere(request: Request): boolean {
  const site = request.headers.get("sec-fetch-site");
  return site ? site === "same-origin" : request.headers.get("origin") === new URL(url).origin;
}

/** Whoever asks for the head of a page gets that of the same page. */
const methodOf = (request: Request) => (request.method === "HEAD" ? "GET" : request.method);

/** Everything under /o/<organization>/, for somebody who is signed in at that organization. */
async function at(organization: string, rest: string[], request: Request): Promise<Response> {
  const paths = {
    notes: `/o/${organization}/notes`,
    search: `/o/${organization}/search`,
    colleagues: `/o/${organization}/colleagues`,
    // Their own pages at Hallkeep. Notes does not know who is an admin there: Hallkeep asks who comes.
    admins: `${issuer}/console/${organization}/people`,
    roles: `${issuer}/console/${organization}/apps`,
    // By way of Hallkeep, which asks nothing of whoever is signed in, and says which roles they have now.
    again: hallkeep.signInPath(`/o/${organization}/notes`, { organization }),
    change: hallkeep.switchPath,
    signOut: hallkeep.signOutPath,
  };
  const does = `${methodOf(request)} ${rest.length > 1 ? `${rest[0]}/:note/${rest[2]}` : rest[0]}`;

  // Whoever changed over to another organization in another tab gets an error here, which `app` below
  // answers with a page. So nothing after this line is ever about another customer than the address says.
  const session = await hallkeep.session(request, { organization });
  const signIn = () => go(paths.again);
  const readsOnly = () => show("Not yours to do", mayNot(paths), 403);
  if (!session) return signIn();

  if (does === "GET search") return show("Search", search(hallkeep.forBrowser(session), notes.list(session.organization.id), paths.notes));

  // From here on by what Hallkeep says, and no more by the address.
  const here = session.organization.id;
  const shown = async (more: { wrong?: string; typed?: string; address?: string } = {}) =>
    show(
      `Notes of ${session.organization.title}`,
      board({ session, notes: notes.list(here), counted: await count(here, session.accessToken), paths, ...more }),
      more.wrong ? 422 : 200,
    );

  if (does === "GET notes") return shown();
  if (request.method !== "POST" || !isFromHere(request)) return nothing(paths.notes);
  if (!session.hasRole("editor")) return readsOnly();

  /** What was typed in the field of a form. Undefined when it is no form, or a file. */
  const typedIn = async (field: string) => {
    const sent = await request.formData().catch(() => null);
    const typed = sent?.get(field) ?? "";
    return sent && typeof typed === "string" ? typed : undefined;
  };
  const unread = () => show("Not a form", told("This could not be read", "Send the form of the page. Nothing was done.", paths.notes), 400);

  if (does === "POST notes") {
    const typed = await typedIn("text");
    if (typed === undefined) return unread();
    const by = { sub: session.person.sub, name: session.person.name ?? "Somebody" };
    const wrong = notes.add(here, by, typed);
    return wrong ? shown({ wrong: `${wrong} Nothing was kept.`, typed }) : go(paths.notes);
  }

  // What comes now cannot be undone, so Hallkeep is asked whether they still have the role at this moment.
  if (does !== "POST notes/:note/remove" && does !== "POST colleagues") return nothing(paths.notes);
  const address = does === "POST colleagues" ? await typedIn("address") : "";
  if (address === undefined) return unread();
  const now = await hallkeep.refresh(request, { organization });
  if (!now) return signIn();
  if (!now.hasRole("editor")) return readsOnly();
  if (does === "POST notes/:note/remove") {
    return notes.remove(here, rest[1] ?? "") ? go(paths.notes) : nothing(paths.notes);
  }
  const wrong = await invite(atHallkeep, now.organization.id, address.trim());
  if (wrong) return shown({ wrong, address });
  // It does not say which of the two it was: Notes is not told who belongs to the organization.
  const words = `If ${address.trim()} is new at ${now.organization.title}, a letter with a link is on its way to them. If they belong here already, they can open Notes now.`;
  return show("Invited", told("They can read the notes here", words, paths.notes));
}

const nothing = (back: string) => show("Not here", told("There is nothing here", "The note was removed, or the address is wrong.", back), 404);

/**
 * Notes' own API, for other programs of whoever makes Notes. It is given the access token of a sign-in and
 * nothing else says who asks: the organization in the address is held against the token's.
 */
async function api(organization: string, request: Request): Promise<Response> {
  const headers = { "cache-control": "no-store" };
  if (request.method === "GET") {
    // Everybody who has the app reads, so the token alone is enough.
    const { organization: here } = await hallkeep.check(request, { organization });
    return Response.json({ notes: notes.list(here.id) }, { headers });
  }
  if (request.method === "POST") {
    // This goes by a role, which no token says: Hallkeep is asked.
    const who = await hallkeep.who(request, { organization });
    if (!who.hasRole("editor")) return Response.json({ error: "not_permitted" }, { status: 403, headers });
    const sent = (await request.json().catch(() => null)) as { text?: unknown } | null;
    const by = { sub: who.person.sub, name: who.person.name ?? "Somebody" };
    const wrong = notes.add(who.organization.id, by, typeof sent?.text === "string" ? sent.text : "");
    return wrong ? Response.json({ error: wrong }, { status: 422, headers }) : new Response(null, { status: 201, headers });
  }
  return new Response(null, { status: 405, headers: { allow: "GET, POST" } });
}

/** Asks the API as another server would: with the access token, which no browser ever sees. */
async function count(organization: string, accessToken: string): Promise<number> {
  const answer = await app(new Request(`${url}/api/o/${organization}/notes`, { headers: { authorization: `Bearer ${accessToken}` } }));
  if (!answer.ok) throw new Error(`Notes' API answered ${answer.status}`);
  return ((await answer.json()) as { notes: unknown[] }).notes.length;
}

export async function app(request: Request): Promise<Response> {
  const parts = new URL(request.url).pathname.split("/").slice(1);
  const isApi = parts[0] === "api";
  try {
    const answer = await hallkeep.handle(request); // the routes under /auth
    if (answer) return answer;

    if (isApi && parts[1] === "o" && parts[2] && parts[3] === "notes" && parts.length === 4) return await api(parts[2], request);
    if (parts[0] === "search.js") return javascript(script);
    if (parts[0] === "back.js") return javascript(back);
    if (parts[0] === "o" && parts[1]) return await at(parts[1], parts.slice(2), request);
    if (parts[0] !== "" || methodOf(request) !== "GET") return nothing("/");

    const session = await hallkeep.session(request);
    if (session) return go(`/o/${session.organization.id}/notes`);
    // Signing up names no organization, since whoever is new gets one of their own. They come back signed in
    // to it, like everybody else, and Notes makes nothing beforehand.
    return show("Notes", front(hallkeep.signInPath("/"), hallkeep.signUpPath("/")));
  } catch (error) {
    if (error instanceof HallkeepError) return isApi ? error.response() : hallkeep.problem(error, request);
    throw error;
  }
}

if (import.meta.main) {
  const { hostname, port } = new URL(url);
  // Without `development: false`, Bun shows whoever asks the words of an error and lines of the source.
  Bun.serve({ hostname, port, fetch: app, development: false });
  console.log(`Notes is listening at ${url}`);
}
