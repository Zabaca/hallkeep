// The page of tests/browser/library/react.spec.ts, as an app would write it.

import { HallkeepProvider, useSession } from "@hallkeep/js/react";
import { createRoot } from "react-dom/client";

function Page() {
  const session = useSession();
  return session ? <p>Kept for {session.person.name}</p> : <p>Nobody is here</p>;
}

createRoot(document.getElementById("page")!).render(
  <HallkeepProvider from={JSON.parse(document.getElementById("given")!.textContent!)}>
    <Page />
  </HallkeepProvider>,
);
