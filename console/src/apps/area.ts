import { type Area, MOST_FOUND } from "../app/area.ts";
import { words } from "./area.words.ts";

export const area: Area = {
  path: "apps",
  title: words.apps,
  place: "bar",
  order: 10,
  needs: "read",
  screen: () => import("./Apps.tsx"),
  things: {
    app: { title: words.kind, needs: "read", part: () => import("./App.tsx") },
    "new-app": { title: words.add, needs: "manage_apps", part: () => import("./AddApp.tsx") },
    // Opened from an app's page.
    "app-look": {
      title: words.look,
      needs: "manage_apps",
      part: () => import("../look/AppLook.tsx"),
    },
    "app-sign-up": {
      title: words.signUp,
      needs: "manage_apps",
      part: () => import("./SignUp.tsx"),
    },
    "app-from-other": {
      title: words.fromOther,
      needs: "read",
      part: () => import("./FromOther.tsx"),
    },
    // By the reference that somebody was shown, so that it opens from any entry.
    why: { title: words.why, needs: "read_audit_log", part: () => import("./Why.tsx") },
  },
  jobs: [
    { title: words.add, words: words.addWords, needs: "manage_apps", to: "apps?open=new-app" },
  ],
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
