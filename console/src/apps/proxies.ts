/*
 * The configurations of docs/front-check, as they are tested there, with the app's host put in the
 * place of the sample one. Each is loaded when it is asked for.
 */

export type ProxyKind = "caddy" | "nginx" | "traefik" | "envoy";

/** The host that every one of them is written for. */
const SAMPLE = "wiki.example.com";

export const proxies: Record<
  ProxyKind,
  { title: string; file: string; load: () => Promise<string> }
> = {
  caddy: {
    title: "Caddy",
    file: "Caddyfile",
    load: async () => (await import("../../../docs/front-check/caddy/Caddyfile?raw")).default,
  },
  nginx: {
    title: "nginx",
    file: "wiki.conf.template",
    load: async () =>
      (await import("../../../docs/front-check/nginx/wiki.conf.template?raw")).default,
  },
  traefik: {
    title: "Traefik",
    file: "wiki.yaml",
    load: async () => (await import("../../../docs/front-check/traefik/wiki.yaml?raw")).default,
  },
  envoy: {
    title: "Envoy",
    file: "envoy.yaml",
    load: async () => (await import("../../../docs/front-check/envoy/envoy.yaml?raw")).default,
  },
};

/** The page beside them, which whoever copies one of them does not have. */
const README = "https://github.com/Zabaca/hallkeep/blob/main/docs/front-check/README.md";

export const forHost = (configuration: string, host: string): string =>
  configuration
    .replaceAll("../README.md", README)
    // A port belongs to the address, and a configuration names the host that it answers as.
    .replaceAll(SAMPLE, host.replace(/:\d+$/, ""));
