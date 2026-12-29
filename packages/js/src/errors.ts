/**
 * What went wrong:
 * - `settings`: what the library was given does not fit, or the app is set up otherwise in Hallkeep. The
 *   words are for whoever runs the app: they go to its log, and no visitor sees them.
 * - `sign_in`: this sign-in cannot be finished. Begin again.
 * - `organization`: somebody is signed in at another organization than the one that was asked for.
 * - `token`: a token was refused.
 * - `unavailable`: Hallkeep did not answer as it should. Try again.
 */
export type ErrorCode = "settings" | "sign_in" | "organization" | "token" | "unavailable";

const STATUS: Record<ErrorCode, number> = {
  settings: 500,
  sign_in: 400,
  organization: 409,
  token: 401,
  unavailable: 503,
};

/** Says what is wrong and what to do about it. It never holds a token, a code or a secret. */
export class HallkeepError extends Error {
  override readonly name = "HallkeepError";
  readonly code: ErrorCode;
  /** The HTTP status to answer with. */
  readonly status: number;
  /** With `organization`: the one that was asked for. */
  readonly organization?: string;

  constructor(code: ErrorCode, message: string, options?: { cause?: unknown; organization?: string }) {
    super(message, options && "cause" in options ? { cause: options.cause } : undefined);
    this.code = code;
    this.status = STATUS[code];
    if (options?.organization !== undefined) this.organization = options.organization;
  }

  /** What may be said to whoever asked. */
  get shown(): string {
    return this.code === "settings" ? "Signing in is not set up right in this app. Whoever runs it finds out why in its log." : this.message;
  }

  /** The answer for an API: with `token`, the header that RFC 6750 asks for. */
  response(): Response {
    const headers = new Headers({ "cache-control": "no-store" });
    if (this.code === "token") headers.set("www-authenticate", 'Bearer error="invalid_token"');
    const error = this.code === "token" ? "invalid_token" : this.code;
    return Response.json({ error, error_description: this.shown }, { status: this.status, headers });
  }
}

/** Where the words of a fault in the settings go. */
export type Log = (words: string) => void;

export const toConsole: Log = (words) => console.error(words);

/** Runs `what`, and has a fault in the settings written down before it goes on. */
export async function noting<T>(log: Log, what: () => Promise<T>): Promise<T> {
  try {
    return await what();
  } catch (error) {
    if (error instanceof HallkeepError && error.code === "settings") log(`Hallkeep: ${error.message}`);
    throw error;
  }
}
