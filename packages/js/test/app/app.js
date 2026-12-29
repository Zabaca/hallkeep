// The app that the tests run on each runtime: a front page, and a few routes that show what the
// library says. It is as short as an app can be, and it hands the access token to whoever asks,
// which no app of yours should.

import { createHallkeep } from "../../dist/index.js";

const page = (body) => new Response(`<!doctype html><meta charset="utf-8"><title>Notes</title>${body}`, {
  headers: { "content-type": "text/html; charset=utf-8", "cache-control": "no-store" },
});
const text = (value) => String(value).replace(/[<>&"]/g, (c) => `&#${c.charCodeAt(0)};`);

export function notes(settings) {
  const hallkeep = createHallkeep({ ...settings, roles: ["editor"] });
  // As a second process of the app would be: its own library over the same store.
  const twin = createHallkeep(settings);

  return async (request) => {
    const answered = await hallkeep.handle(request);
    if (answered) return answered;
    const url = new URL(request.url);
    try {
      if (url.pathname === "/api") return Response.json(await hallkeep.check(request));
      if (url.pathname === "/api/who") return Response.json(await hallkeep.who(request));
      if (url.pathname === "/refresh") {
        const both = await Promise.all([hallkeep.refresh(request), twin.refresh(request)]);
        return Response.json(both.map((session) => session?.person ?? null));
      }
      const session = await hallkeep.session(request);
      if (url.pathname === "/me") {
        if (!session) return new Response(null, { status: 401 });
        const { person, organization, roles } = session;
        return Response.json({ ...person, organization, roles });
      }
      if (url.pathname.startsWith("/at/")) {
        const there = await hallkeep.session(request, { organization: url.pathname.slice("/at/".length) });
        return Response.json({ mayWrite: there?.hasRole("editor") });
      }
      if (url.pathname === "/token") return Response.json({ accessToken: session?.accessToken });
      if (url.pathname !== "/" && url.pathname !== "/reports") return new Response(null, { status: 404 });
      const title = url.pathname === "/" ? "Notes" : "Reports";
      if (!session) return page(`<h1>${title}</h1><a href="${hallkeep.signInPath(url.pathname)}">Sign in</a>`);
      return page(`<h1>${title}</h1><p>Signed in as ${text(session.person.name)}, ${text(session.person.email)}</p>
        <form method="post" action="${hallkeep.signOutPath}"><button>Sign out</button></form>
        <p>At ${text(session.organization.title)}</p>
        <form method="post" action="${hallkeep.switchPath}"><input type="hidden" name="return_to" value="${url.pathname}">
        <button>Another organization</button></form>`);
    } catch (error) {
      if (error.name === "HallkeepError") return error.response();
      throw error;
    }
  };
}
