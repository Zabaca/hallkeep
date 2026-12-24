import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { brotliCompressSync, constants, gzipSync } from "node:zlib";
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

/** Beside each file the same one compressed, for the program to send as it is. Fonts are already. */
const compressed: Plugin = {
  name: "hallkeep:compressed",
  apply: "build",
  writeBundle({ dir }) {
    if (dir === undefined) return;
    for (const file of readdirSync(dir, { recursive: true, withFileTypes: true })) {
      if (!file.isFile() || !/\.(html|js|css|svg)$/.test(file.name)) continue;
      const path = join(file.parentPath, file.name);
      const body = readFileSync(path);
      const best = { params: { [constants.BROTLI_PARAM_QUALITY]: constants.BROTLI_MAX_QUALITY } };
      writeFileSync(`${path}.gz`, gzipSync(body, { level: 9 }));
      writeFileSync(`${path}.br`, brotliCompressSync(body, best));
    }
  },
};

/** What the server answers itself, for a console that runs from here. See README.md. */
const server =
  "^/(api|assets|sign-in|sign-out|setup|recover|passkeys|apps|no-access|oauth|console/_(sign-in|back))(/|\\?|$)|^/$";

export default defineConfig(({ command }) => ({
  // Where `crates/console` serves it. An underscore is in no organization's short name.
  base: command === "build" ? "/console/" : "/",
  build: { assetsDir: "_assets", assetsInlineLimit: 0, modulePreload: { polyfill: false } },
  plugins: [react(), englishOnly, compressed],
  // Strict, because the server only takes changes from the address it was told is its own.
  server: { port: 5173, strictPort: true, proxy: { [server]: "http://127.0.0.1:8080" } },
  // Named so that the dev server has them before the first test asks, and never reloads mid-way.
  optimizeDeps: {
    include: ["react", "react-dom/client", "react/jsx-dev-runtime", "react-aria-components"],
    exclude: [],
  },
}));
