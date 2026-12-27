import { type Area, MOST_FOUND } from "../app/area.ts";
import { words } from "./area.words.ts";
import { doing } from "./does.ts";

export const area: Area = {
  path: "agents",
  title: words.title,
  place: "more",
  order: 20,
  needs: "read",
  screen: () => import("./Agents.tsx"),
  things: {
    agent: { title: words.agent, needs: "read", part: () => import("./Agent.tsx") },
    "new-agent": { title: words.adding, needs: "manage_agents", part: () => import("./Add.tsx") },
    "new-key": { title: words.newKey, needs: "manage_agents", part: () => import("./NewKey.tsx") },
  },
  jobs: [
    {
      title: words.adding,
      words: words.addingWords,
      needs: "manage_agents",
      to: "agents?open=new-agent",
    },
  ],
  finds: {
    title: words.title,
    order: 25,
    needs: "read",
    look: async (api, typed, signal) => {
      const asked = { search: typed, limit: MOST_FOUND };
      const { value } = await api.get("/agents", {}, asked, { signal });
      return {
        more: value.next !== null,
        items: value.items.map((one) => ({
          id: `agent.${one.id}`,
          kind: "agent",
          title: one.name,
          note: words.short[doing(one.key)],
        })),
      };
    },
  },
  told: words.told,
  fixes: words.fixes,
};
