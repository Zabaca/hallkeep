/**
 * What went wrong:
 * - `settings`: what the library was given does not fit, or the app is set up otherwise in Hallkeep.
 * - `sign_in`: this sign-in cannot be finished. Begin again.
 * - `token`: a token was refused.
 * - `unavailable`: Hallkeep did not answer as it should. Try again.
 */
export type ErrorCode = "settings" | "sign_in" | "token" | "unavailable";

const STATUS: Record<ErrorCode, number> = {
  settings: 500,
  sign_in: 400,
  token: 401,
  unavailable: 503,
};

/** Says what is wrong and what to do about it. It never holds a token, a code or a secret. */
export class HallkeepError extends Error {
  override readonly name = "HallkeepError";
  readonly code: ErrorCode;
  /** The HTTP status to answer with. */
  readonly status: number;

  constructor(code: ErrorCode, message: string, options?: { cause?: unknown }) {
    super(message, options);
    this.code = code;
    this.status = STATUS[code];
  }

  /** The answer for an API: with `token`, the header that RFC 6750 asks for. */
  response(): Response {
    const headers = new Headers({ "cache-control": "no-store" });
    if (this.code === "token") headers.set("www-authenticate", 'Bearer error="invalid_token"');
    const error = this.code === "token" ? "invalid_token" : this.code;
    return Response.json({ error, error_description: this.message }, { status: this.status, headers });
  }
}
