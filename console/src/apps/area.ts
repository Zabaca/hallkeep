import { type Area, MOST_FOUND } from "../app/area.ts";
import { words } from "./App.words.ts";

/** Its page comes with ticket 22. An app opens beside whatever names it. */
export const area: Area = {
  path: "apps",
  title: words.apps,
  place: "bar",
  order: 10,
  needs: "read",
  things: { app: { title: words.kind, needs: "read", part: () => import("./App.tsx") } },
  finds: {
    title: words.apps,
    order: 30,
    needs: "read",
    look: async (api, search, signal) => {
      const { value } = await api.get("/apps", {}, { search, limit: MOST_FOUND }, { signal });
      return {
        more: value.next !== null,
        items: value.items.map((one) => ({
          id: `app.${one.id}`,
          kind: "app",
          title: one.title,
          note: one.name,
        })),
      };
    },
  },
  told: words.told,
  settings: words.changed,
  fixes: words.fixes,
};
