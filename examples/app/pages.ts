// The pages of Notes, as text. What people wrote, and what an organization calls itself, is always shown as
// text: `html` escapes whatever is put into it, and only what it made itself goes in as it is.

import type { ForBrowser, Session } from "@hallkeep/js";
import type { Note } from "./notes.ts";

class Html {
  constructor(readonly text: string) {}
}

function written(value: unknown): string {
  if (value instanceof Html) return value.text;
  if (Array.isArray(value)) return value.map(written).join("");
  if (value === undefined || value === null || value === false) return "";
  return String(value).replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
}

function html(parts: TemplateStringsArray, ...values: unknown[]): Html {
  return new Html(parts.reduce((all, part, i) => all + written(values[i - 1]) + part));
}

const STYLE = `
:root { color-scheme: light dark; --line: light-dark(#d9d5cc, #3a3936); --soft: light-dark(#625d53, #aaa69c); --go: light-dark(#1f5c4a, #8fd3bb); }
* { box-sizing: border-box; }
body { margin: 0 auto; max-width: 42rem; padding: 1rem; font: 1rem/1.5 system-ui, sans-serif; background: light-dark(#fbfaf7, #1b1b1a); color: light-dark(#22211e, #eceae4); overflow-wrap: anywhere; }
header { display: flex; flex-wrap: wrap; gap: .5rem 1rem; align-items: center; border-bottom: 1px solid var(--line); padding-bottom: .75rem; }
header p { margin: 0; flex: 1 1 14rem; }
header form { margin: 0; }
h1 { font-size: 1.6rem; line-height: 1.25; margin: 1.5rem 0 .5rem; }
h2 { font-size: 1.15rem; margin: 1.5rem 0 .5rem; }
small, .soft { color: var(--soft); font-size: .9rem; }
textarea { min-height: 5rem; }
textarea, input { display: block; width: 100%; margin: .25rem 0 .5rem; padding: .5rem; font: inherit; color: inherit; background: transparent; border: 1px solid var(--soft); border-radius: .4rem; }
button, .button { font: inherit; padding: .45rem .8rem; border: 1px solid var(--soft); border-radius: .4rem; background: transparent; color: inherit; cursor: pointer; text-decoration: none; display: inline-block; }
.go { background: var(--go); border-color: var(--go); color: light-dark(#fff, #10231d); }
:focus-visible { outline: 3px solid var(--go); outline-offset: 2px; }
ul { list-style: none; margin: 1.5rem 0; padding: 0; }
li { border-top: 1px solid var(--line); padding: .75rem 0; }
li p { margin: 0 0 .25rem; white-space: pre-wrap; }
li form { float: right; margin-left: 1rem; }
[role=alert] { border-left: 4px solid; padding-left: .75rem; }
`;

const STYLE_IS = new Bun.CryptoHasher("sha256").update(STYLE).digest("base64");

/** `issuer` is where a form may lead on to: signing out and changing over go by way of Hallkeep, and a
 * browser holds that against the policy too. */
export function page(issuer: string, title: string, body: Html, status = 200): Response {
  const whole = html`<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width">
<title>${title}</title><style>${new Html(STYLE)}</style>${body}</html>`;
  return new Response(whole.text, {
    status,
    headers: {
      "content-type": "text/html; charset=utf-8",
      // It is somebody's at one customer, so nothing on the way keeps it for the next who asks. A browser
      // still may, for its button Back: see back.js.
      "cache-control": "no-store",
      "content-security-policy": `default-src 'none'; style-src 'sha256-${STYLE_IS}'; script-src 'self'; connect-src 'self'; form-action 'self' ${new URL(issuer).origin}; base-uri 'none'; frame-ancestors 'none'`,
      "referrer-policy": "same-origin",
    },
  });
}

/** For whoever is not signed in. */
export function front(signIn: string, signUp: string): Html {
  return html`<main><h1>Notes</h1><p>What everybody at your place should know, on one page.</p>
<p><a class="button go" href="${signIn}">Sign in</a> <a class="button" href="${signUp}">Sign up</a></p>
<p class="soft">Whoever signs up starts with an organization of their own. If a colleague invited you, open the link in that letter instead.</p></main>`;
}

/** The way to the role, for whoever only reads. */
interface ToRole {
  notes: string;
  roles: string;
  again: string;
}

/** Whoever has just signed up reads this first: they own their organization, and Notes gives nobody a role. */
const toRole = ({ roles, again }: ToRole) =>
  html`Writing, removing and inviting take the role Editor. Whoever looks after your organization gives it <a href="${roles}">in its pages at Hallkeep</a>, under Notes. If that is you, give it to yourself. Then <a href="${again}">open Notes again</a>, which counts it at once.`;

export function mayNot(paths: ToRole): Html {
  return html`<main><h1>You read the notes here</h1><p>Nothing was changed. ${toRole(paths)}</p><p><a class="button" href="${paths.notes}">Back to the notes</a></p></main>`;
}

interface Shown {
  session: Session<"editor">;
  notes: readonly Note[];
  /** How many there are, by Notes' own API. */
  counted: number;
  paths: ToRole & { search: string; colleagues: string; admins: string; change: string; signOut: string };
  /** What was wrong with the form that was sent, and what was typed into it: a note, or an address. */
  wrong?: string | undefined;
  typed?: string;
  address?: string;
}

export function board({ session, notes, counted, paths, wrong, typed = "", address = "" }: Shown): Html {
  const { person, organization } = session;
  const mayWrite = session.hasRole("editor");
  const one = (note: Note) => html`<li>${
    mayWrite &&
    html`<form method="post" action="${paths.notes}/${note.id}/remove"><button aria-label="Remove the note: ${note.text.slice(0, 80)}">Remove</button></form>`
  }<p>${note.text}</p><small>${note.by.name}, ${note.at.toISOString().slice(0, 16).replace("T", " ")} UTC</small></li>`;
  return html`<script src="/back.js" data-who="${person.sub}"></script><header><p><b>${organization.title}</b><br><small>${person.name}, ${mayWrite ? "who writes and removes notes here" : "who reads the notes here"}</small></p>
<form method="post" action="${paths.change}"><button>Change organization</button></form>
<form method="post" action="${paths.signOut}"><button>Sign out</button></form></header>
<main><h1>Notes of ${organization.title}</h1>
${wrong && html`<p role="alert">${wrong}</p>`}
${!mayWrite && html`<p>${toRole(paths)}</p>`}
${mayWrite && html`<form method="post" action="${paths.notes}"><label for="text">A new note</label><textarea id="text" name="text" required maxlength="1000">${typed}</textarea><button class="go">Keep it</button></form>`}
${notes.length === 0 ? html`<p class="soft">There are no notes here yet.</p>` : html`<ul>${notes.map(one)}</ul>`}
<p class="soft">Notes has an API too, and it counts ${counted} here. <a href="${paths.search}">Search them</a></p>
${mayWrite && html`<h2>A colleague</h2><form method="post" action="${paths.colleagues}"><label for="address">The email address of somebody who is to read the notes here</label><input id="address" name="address" type="email" required maxlength="254" autocomplete="off" value="${address}"><button>Invite them</button></form>`}
<p class="soft">For admins of ${organization.title}: <a href="${paths.admins}">who belongs to it, and who writes</a></p></main>`;
}

/** What `search.tsx` is given. */
export interface Searched {
  from: ForBrowser<"editor">;
  notes: { id: string; text: string; by: string }[];
  back: string;
}

/** The page that React fills. What it is given stands in it as text that no browser runs. */
export function search(from: ForBrowser<"editor">, notes: readonly Note[], back: string): Html {
  const given: Searched = { from, notes: notes.map(({ id, text, by }) => ({ id, text, by: by.name })), back };
  // `</script>` in a note would end it.
  const text = new Html(JSON.stringify(given).replaceAll("<", "\\u003c"));
  return html`<div id="page"></div><script type="application/json" id="given">${text}</script><script type="module" src="/search.js"></script>`;
}

export function told(title: string, words: string, back: string): Html {
  return html`<main><h1>${title}</h1><p>${words}</p><p><a class="button" href="${back}">Back to the notes</a></p></main>`;
}
