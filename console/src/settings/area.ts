import type { Area } from "../app/area.ts";
import { words } from "./area.words.ts";

const job = (title: string, more: string, id: string) => ({
  title,
  words: more,
  needs: "change_organization" as const,
  to: `settings?open=setting.${id}`,
});

export const area: Area = {
  path: "settings",
  title: words.settings,
  place: "more",
  order: 30,
  customer: { order: 20, title: words.customerSignIn },
  needs: "read",
  screen: () => import("./Settings.tsx"),
  things: {
    setting: { title: words.setting, needs: "read", part: () => import("./Setting.tsx") },
  },
  jobs: [
    job(words.signIn, words.signInWords, "signin"),
    job(words.domains, words.domainsWords, "domains"),
    job(words.lasting, words.lastingWords, "lasting"),
    job(words.agents, words.agentsWords, "agents"),
    job(words.mail, words.mailWords, "mail"),
    job(words.log, words.logWords, "log"),
    job(words.name, words.nameWords, "name"),
    job(words.look, words.lookWords, "look"),
  ],
  told: words.told,
  settings: words.changed,
};
