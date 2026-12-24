import { type Area, MOST_FOUND } from "../app/area.ts";
import { words } from "./Person.words.ts";

/** Its page comes with ticket 23. A person opens beside whatever names them. */
export const area: Area = {
  path: "people",
  title: words.people,
  place: "bar",
  order: 20,
  needs: "read",
  things: {
    person: { title: words.kind, needs: "read", part: () => import("./Person.tsx") },
  },
  finds: {
    title: words.people,
    order: 20,
    needs: "read",
    look: async (api, search, signal) => {
      const { value } = await api.get("/people", {}, { search, limit: MOST_FOUND }, { signal });
      return {
        more: value.next !== null,
        items: value.items.map((one) => ({
          id: `person.${one.id}`,
          kind: "person",
          title: one.name,
          note: one.address,
        })),
      };
    },
  },
  told: words.told,
  fixes: words.fixes,
};
