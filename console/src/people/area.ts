import { type Area, MOST_FOUND } from "../app/area.ts";
import { words } from "./area.words.ts";

export const area: Area = {
  path: "people",
  title: words.people,
  place: "bar",
  order: 20,
  needs: "read",
  screen: () => import("./People.tsx"),
  things: {
    person: { title: words.person, needs: "read", part: () => import("./Person.tsx") },
    "new-person": { title: words.adding, needs: "manage_people", part: () => import("./Add.tsx") },
    invitation: { title: words.invitation, needs: "read", part: () => import("./Invitation.tsx") },
    leaving: { title: words.leaving, needs: "manage_people", part: () => import("./Leaving.tsx") },
  },
  jobs: [
    {
      title: words.adding,
      words: words.otherWords,
      needs: "manage_people",
      to: "people?open=new-person",
    },
  ],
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
