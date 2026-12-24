import react from "@vitejs/plugin-react";
import { defineConfig, type Plugin } from "vite";

/**
 * React Aria ships its few own phrases in over thirty languages, about 7 KB compressed. The
 * console's words are English, so every one of them is answered with English.
 */
const englishOnly: Plugin = {
  name: "hallkeep:english-only",
  enforce: "pre",
  load(id) {
    const file =
      /(react-aria|react-stately|react-aria-components)\/.*intl\/.*\/?([a-z]{2}-[A-Z]{2})\.(mjs|js)$/.exec(
        id,
      );
    if (file === null || file[2] === "en-US") return undefined;
    return `export { default } from "./en-US.${file[3]}";`;
  },
};

export default defineConfig({
  plugins: [react(), englishOnly],
  server: { port: 5173 },
  // Named so that the dev server has them before the first test asks, and never reloads mid-way.
  optimizeDeps: {
    include: ["react", "react-dom/client", "react/jsx-dev-runtime", "react-aria-components"],
    exclude: [],
  },
});
