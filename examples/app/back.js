// Asks who is there when a page of Notes is seen again. A browser may show it as it was, although somebody
// signed out in Hallkeep meanwhile. The library's README says when.
const { who } = document.currentScript.dataset;
function again() {
  document.documentElement.hidden = true;
  location.replace(location.href.split("#")[0]); // reload() would send a form again, as whoever is there now
}
addEventListener("pageshow", (event) => event.persisted && again());
document.addEventListener("visibilitychange", async () => {
  if (document.hidden) return;
  const answer = await fetch("/auth/me", { cache: "no-store" }).catch(() => undefined);
  if (!answer?.ok) return; // that says nothing about who is there
  const { visitor } = await answer.json();
  if (visitor?.person.sub !== who) again();
});
