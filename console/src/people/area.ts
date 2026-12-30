import { type Area, MOST_FOUND } from "../app/area.ts";
import { words } from "./area.words.ts";
import { inReach } from "./roles.ts";

const LEAVING = /^(.*?\S)(?:\s+is)?\s+(?:leaving|leaves|leave)$/i;

export const area: Area = {
  path: "people",
  title: words.people,
  place: "bar",
  order: 20,
  customer: { order: 10 },
  needs: "read",
  screen: () => import("./People.tsx"),
  things: {
    person: { title: words.person, needs: "read", part: () => import("./Person.tsx") },
    "new-person": { title: words.adding, needs: "manage_people", part: () => import("./Add.tsx") },
    invitation: { title: words.invitation, needs: "read", part: () => import("./Invitation.tsx") },
    "not-come": { title: words.notCome, needs: "read", part: () => import("./NotCome.tsx") },
    leaving: { title: words.leaving, needs: "manage_people", part: () => import("./Leaving.tsx") },
    "several-leaving": {
      title: words.severalLeaving,
      needs: "manage_people",
      part: () => import("./Several.tsx"),
    },
  },
  jobs: [
    {
      title: words.adding,
      words: words.otherWords,
      needs: "manage_people",
      to: "people?open=new-person",
    },
    {
      title: words.severalLeaving,
      words: words.severalWords,
      needs: "manage_people",
      to: "people?open=several-leaving",
    },
  ],
  finds: {
    title: words.people,
    order: 20,
    needs: "read",
    look: async (api, typed, signal, organization) => {
      // "Lena is leaving" finds the way to end Lena's membership, for who may.
      const leaving = LEAVING.exec(typed)?.[1];
      const search = leaving ?? typed;
      const may = leaving !== undefined && organization.may("manage_people");
      const { value } = await api.get("/people", {}, { search, limit: MOST_FOUND }, { signal });
      return {
        more: value.next !== null,
        items: value.items.map((one) => {
          const ends = may && inReach(organization.role, one.roles);
          return {
            id: ends ? `leaving.${one.id}` : `person.${one.id}`,
            kind: "person",
            title: ends ? words.isLeaving(one.name) : one.name,
            note: one.address,
          };
        }),
      };
    },
  },
  told: words.told,
  fixes: words.fixes,
};
