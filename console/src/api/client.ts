import { fromBody, type Problem, ProblemError, toProblem } from "../lib/problem.ts";
import { words } from "../lib/problem.words.ts";
import type { paths } from "./schema.ts";
import { inOurWords } from "./words.ts";

/*
 * Asks the API. What can be asked, what goes with it and what comes back is in schema.ts, which is
 * made of the API's own description, so a mistake is one the compiler finds.
 */

type Root = "/api/v1/organizations/{organization}";
type Method = "get" | "post" | "put" | "patch" | "delete";

/** The routes inside an organization, by the rest of their path. */
type Inside = { [P in keyof paths as P extends `${Root}${infer Rest}` ? Rest : never]: paths[P] };

export type Path<M extends Method> = {
  [P in keyof Inside]: Inside[P] extends Record<M, { responses: unknown }> ? P : never;
}[keyof Inside];

type Operation<M extends Method, P extends Path<M>> =
  Inside[P] extends Record<M, infer O> ? O : never;

type Names<P> = P extends `${string}{${infer Name}}${infer Rest}` ? Name | Names<Rest> : never;

/** What stands in the path. An id or a short name. */
export type Params<P> = Record<Names<P>, string>;

type QueryOf<M extends Method, P extends Path<M>> =
  Operation<M, P> extends { parameters: { query?: infer Q } } ? NonNullable<Q> : never;

export type Query<P extends Path<"get">> = QueryOf<"get", P>;

export type Body<M extends Method, P extends Path<M>> =
  Operation<M, P> extends { requestBody: { content: { "application/json": infer B } } }
    ? B
    : undefined;

type Json<R> = R extends { content: { "application/json": infer J } } ? J : never;

export type Answer<M extends Method, P extends Path<M>> =
  Operation<M, P> extends { responses: infer R }
    ? { [S in keyof R]: S extends 200 | 201 ? Json<R[S]> : never }[keyof R]
    : never;

export type Me = Json<paths["/api/v1/me"]["get"]["responses"][200]>;
export type MyOrganization = Me["organizations"][number];
export type Permission = MyOrganization["permissions"][number];

/** What came back, and which version of it when it has one. */
export interface Got<T> {
  value: T;
  /** To send with a change that rests on this. Only some things have it. */
  version?: string | undefined;
  /** What the API says beside a change, such as that a configuration file sets what was changed. */
  warning?: string | undefined;
}

export interface Extra {
  signal?: AbortSignal | undefined;
  /** The version that the change rests on. */
  version?: string | undefined;
  /** The same for each try to create the same thing, so that it is created once. */
  once?: string | undefined;
}

let sessionOver: (asked: number) => void = () => {};

/**
 * Who is told when the API says that nobody is signed in any more, and when that was asked, by
 * `performance.now`.
 */
export const onSessionOver = (tell: (asked: number) => void): void => {
  sessionOver = tell;
};

let unsure: () => void = () => {};

/** Who is told when a change may have been made and nobody can say whether it was. */
export const onUnsure = (tell: () => void): void => {
  unsure = tell;
};

let mayChange = async (): Promise<void> => {};

/** Asked before anything is changed. What it throws is what is wrong, and nothing is sent. */
export const beforeChange = (ask: () => Promise<void>): void => {
  mayChange = ask;
};

const LONGEST = 30_000;
const TRIES = 4;

const wait = (seconds: number, signal: AbortSignal | undefined) =>
  new Promise<void>((resolve, reject) => {
    const timer = setTimeout(resolve, seconds * 1000);
    signal?.addEventListener("abort", () => {
      clearTimeout(timer);
      reject(signal.reason);
    });
  });

/** No answer came. What was asked for may be done all the same, unless it was only to read. */
const lost = (method: string, extra: Extra): Problem => {
  if (method === "GET") return words.unreachable;
  unsure();
  return extra.once === undefined ? words.maybeDone : words.maybeMade;
};

const maybeDone = /^(took_too_long|database_interrupted)$/;

const send = async (method: string, path: string, body: unknown, extra: Extra) => {
  const headers: Record<string, string> = { accept: "application/json" };
  if (body !== undefined) headers["content-type"] = "application/json";
  if (extra.version !== undefined) headers["if-match"] = extra.version;
  if (extra.once !== undefined) headers["idempotency-key"] = extra.once;
  const late = AbortSignal.timeout(LONGEST);
  const signal = extra.signal === undefined ? late : AbortSignal.any([late, extra.signal]);
  const init: RequestInit = { method, headers, signal, cache: "no-store" };
  if (body !== undefined) init.body = JSON.stringify(body);
  try {
    const answer = await fetch(path, init);
    // Read here, because it can still break off.
    return { answer, text: await answer.text() };
  } catch (thrown) {
    if (extra.signal?.aborted === true) throw thrown;
    throw new ProblemError(lost(method, extra));
  }
};

const read = (text: string): unknown => {
  try {
    return JSON.parse(text);
  } catch {
    return undefined;
  }
};

/** Everything goes through here. `path` is the whole path. */
export const request = async <T>(
  method: Method,
  path: string,
  body?: unknown,
  extra: Extra = {},
): Promise<Got<T>> => {
  for (let tried = 1; ; tried += 1) {
    // Also before it is sent again: whoever waited out a limit may be somebody else by then.
    if (method !== "get") await mayChange();
    const asked = performance.now();
    const { answer, text } = await send(method.toUpperCase(), path, body, extra);
    const value = read(text);
    if (answer.ok && value !== undefined) {
      const version = answer.headers.get("etag") ?? undefined;
      const warning = answer.headers.get("hallkeep-warning") ?? undefined;
      return { value: value as T, version, warning };
    }
    // Nothing was done, and the API says how soon it can be.
    if (answer.status === 429 && tried < TRIES) {
      await wait(Math.min(Number(answer.headers.get("retry-after")) || 1, 5), extra.signal);
      continue;
    }
    const sent = fromBody(value);
    // Something in between answered, such as a proxy whose Hallkeep is away.
    if (sent === undefined) throw new ProblemError(lost(method.toUpperCase(), extra));
    const ours = inOurWords(sent);
    const open = maybeDone.test(sent.code);
    const problem = open ? { ...ours, fix: lost(method.toUpperCase(), extra).fix } : ours;
    if (answer.status === 401) sessionOver(asked);
    throw new ProblemError(problem);
  }
};

const address = (organization: string, path: string, params: object, query: object = {}) => {
  const values = params as Record<string, string>;
  const inside = path.replace(/\{(\w+)\}/g, (_, name) => encodeURIComponent(values[name] ?? ""));
  const sent = new URLSearchParams();
  for (const [name, value] of Object.entries(query)) {
    // What can be there more than once is a list.
    for (const one of Array.isArray(value) ? value : [value]) {
      if (one !== undefined) sent.append(name, String(one));
    }
  }
  const search = sent.size === 0 ? "" : `?${sent}`;
  return `/api/v1/organizations/${encodeURIComponent(organization)}${inside}${search}`;
};

/** The API in one organization. */
export const apiOf = (organization: string) => ({
  organization,
  get: <P extends Path<"get">>(path: P, params: Params<P>, query?: Query<P>, extra?: Extra) =>
    request<Answer<"get", P>>("get", address(organization, path, params, query), undefined, extra),
  post: <P extends Path<"post">>(
    path: P,
    params: Params<P>,
    body: Body<"post", P>,
    extra?: Extra,
    query?: QueryOf<"post", P>,
  ) => {
    const at = address(organization, path, params, query);
    return request<Answer<"post", P>>("post", at, body, extra);
  },
  put: <P extends Path<"put">>(path: P, params: Params<P>, body: Body<"put", P>, extra?: Extra) =>
    request<Answer<"put", P>>("put", address(organization, path, params), body, extra),
  patch: <P extends Path<"patch">>(
    path: P,
    params: Params<P>,
    body: Body<"patch", P>,
    extra?: Extra,
  ) => request<Answer<"patch", P>>("patch", address(organization, path, params), body, extra),
  remove: <P extends Path<"delete">>(
    path: P,
    params: Params<P>,
    extra?: Extra,
    query?: QueryOf<"delete", P>,
  ) => {
    const at = address(organization, path, params, query);
    return request<Answer<"delete", P>>("delete", at, undefined, extra);
  },
});

export type Api = ReturnType<typeof apiOf>;

export const whoAmI = (extra?: Extra) => request<Me>("get", "/api/v1/me", undefined, extra);

export { toProblem };
