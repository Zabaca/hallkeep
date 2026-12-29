// The page that searches the notes, in the browser and with React. It was given the notes of one customer
// when it was made, so it is covered once this browser is somebody else's, or at another customer.

import { HallkeepProvider, SignOut, SwitchOrganization, useSession } from "@hallkeep/js/react";
import { useState } from "react";
import { createRoot } from "react-dom/client";
import type { Searched } from "./pages.ts";

function Search({ notes, back }: Pick<Searched, "notes" | "back">) {
  const session = useSession<"editor">();
  const [asked, setAsked] = useState("");
  if (!session) return null;
  const found = notes.filter((note) => note.text.toLowerCase().includes(asked.toLowerCase()));
  return (
    <>
      <header>
        <p>
          <b>{session.organization.title}</b>
          <br />
          <small>{session.person.name}</small>
        </p>
        <SwitchOrganization />
        <SignOut />
      </header>
      <main>
        <h1>Search the notes of {session.organization.title}</h1>
        <label htmlFor="asked">Words in a note</label>
        <input id="asked" type="search" value={asked} onChange={(event) => setAsked(event.target.value)} />
        <p role="status">{found.length === 1 ? "1 note" : `${found.length} notes`}</p>
        <ul>
          {found.map((note) => (
            <li key={note.id}>
              <p>{note.text}</p>
              <small>{note.by}</small>
            </li>
          ))}
        </ul>
        <p>
          <a href={back}>{session.hasRole("editor") ? "Write or remove notes" : "Back to the notes"}</a>
        </p>
      </main>
    </>
  );
}

const { from, ...page } = JSON.parse(document.getElementById("given")!.textContent!) as Searched;
createRoot(document.getElementById("page")!).render(
  <HallkeepProvider from={from}>
    <Search {...page} />
  </HallkeepProvider>,
);
