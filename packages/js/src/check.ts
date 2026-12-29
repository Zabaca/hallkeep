// Whose an access token is, in an API: by Hallkeep's keys and without asking it, or by asking it now.

import { errors, jwtVerify } from "jose";
import * as oidc from "openid-client";
import { HallkeepError, type Log, noting, toConsole } from "./errors.ts";
import { ALGORITHMS, issuerAt } from "./issuer.ts";
import { askedFor, claimedId, mustBeAt, type Present, presents, told } from "./person.ts";

export interface TokenCheckOptions {
  /** Hallkeep's public address, exactly as it is set there. */
  issuer: string;
  /** The client id of the app whose tokens this API takes. */
  clientId: string;
  /** Where the words of a fault in these settings go. The console without it. */
  log?: Log;
  fetch?: typeof globalThis.fetch;
}

/** What a token has to be, beside good. */
export interface At {
  /** The id of the organization that this is about, from the address or the body of the request. A sign-in
   * at another one is refused with the code `organization`. Left out, any will do; given as undefined, it is
   * an error. */
  organization?: string;
}

/** Who a token is for, and what it was given. */
export interface TokenClaims {
  /** The same at every organization that they come through. See `Person`. */
  sub: string;
  /** The organization that the sign-in is for: what this token may see and change is of this one alone. */
  organization: { id: string };
  scopes: string[];
  /** The sign-in that it came of. */
  sid?: string;
  expiresAt: Date;
}

/** Takes a request with `Authorization: Bearer <token>`, or the token itself. It asks nobody, so what it
 * says was true when the token was made, five minutes ago at most. */
export type TokenCheck = (sent: Request | string, at?: At) => Promise<TokenClaims>;

/** The same, and then asks Hallkeep whether it is still so, and what their roles are now. */
export type TokenWho<Role extends string = string> = (sent: Request | string, at?: At) => Promise<Present<Role>>;

function bearer(sent: Request | string): string {
  if (typeof sent === "string") return sent;
  const found = /^Bearer +([^ ]+)$/i.exec(sent.headers.get("authorization") ?? "");
  if (!found?.[1]) {
    throw new HallkeepError("token", "There is no token. Send the header Authorization: Bearer <access token>.");
  }
  return found[1];
}

/** Whether it was the keys that could not be read, so that nothing is known of what was sent. */
export function keysAreAway(error: unknown): boolean {
  if (error instanceof errors.JWKSTimeout || error instanceof TypeError) return true;
  return error instanceof errors.JOSEError && error.code === "ERR_JOSE_GENERIC";
}

function refused(error: unknown, issuer: string, clientId: string): Error {
  const say = (message: string) => new HallkeepError("token", message, { cause: error });
  if (error instanceof errors.JWTExpired) {
    return say("The token has ended. Refresh the sign-in and send the new one.");
  }
  if (error instanceof errors.JWTClaimValidationFailed) {
    if (error.claim === "aud") return say(`The token is for another app. Send one that was given to the app ${clientId}.`);
    if (error.claim === "iss") return say(`The token is not from ${issuer}. Send one from that Hallkeep.`);
    if (error.claim === "typ") return say("This is not an access token. Send the access token, not the ID token or another.");
    return say(`The token's ${error.claim} is not right. Send an access token as Hallkeep gave it.`);
  }
  if (keysAreAway(error)) {
    return new HallkeepError("unavailable", `Hallkeep's keys could not be read from ${issuer}. Try again.`, { cause: error });
  }
  if (error instanceof errors.JOSEError) return say("The token cannot be checked against Hallkeep's keys. Send an access token as Hallkeep gave it.");
  return error as Error;
}

export function tokenCheck(options: TokenCheckOptions): TokenCheck {
  const { issuer, clientId, log = toConsole } = options;
  if (!clientId) throw new HallkeepError("settings", "The clientId is missing. It is the app's client id in Hallkeep.");
  const read = issuerAt(issuer, clientId, undefined, options.fetch);

  async function check(token: string): Promise<TokenClaims> {
    const { keys } = await read();
    let claims: Record<string, unknown>;
    try {
      ({ payload: claims } = await jwtVerify(token, keys, {
        issuer,
        audience: clientId,
        // What makes it an access token (RFC 9068). An ID token is for the app and not for an API.
        typ: "at+jwt",
        algorithms: ALGORITHMS,
        requiredClaims: ["exp", "iat", "sub"],
        clockTolerance: 5,
      }));
    } catch (error) {
      throw refused(error, issuer, clientId);
    }
    const id = claimedId(claims);
    if (!id) {
      throw new HallkeepError("token", "The token does not say which organization it is for. Refresh the sign-in and send the new one. When that says none either, this Hallkeep is older than the library.");
    }
    const { sub, scope, sid, exp } = claims as { sub: string; scope?: unknown; sid?: unknown; exp: number };
    return {
      sub,
      organization: { id },
      scopes: typeof scope === "string" ? scope.split(" ").filter(Boolean) : [],
      ...(typeof sid === "string" ? { sid } : {}),
      expiresAt: new Date(exp * 1000),
    };
  }

  return (sent, at) =>
    noting(log, async () => {
      const asked = askedFor(at);
      const claims = await check(bearer(sent));
      mustBeAt(asked, { id: claims.organization.id, title: "" });
      return claims;
    });
}

export interface TokenWhoOptions<Role extends string = string> extends TokenCheckOptions {
  /** The app's own roles, by their short names, as in `Options`. */
  roles?: readonly Role[];
}

/**
 * For what a role decides, or what cannot be undone: `tokenCheck` first, and then Hallkeep is asked who
 * this is by now. Each call is one request to it.
 */
export function tokenWho<const Role extends string = never>(options: TokenWhoOptions<Role>): TokenWho<Role> {
  const { issuer, clientId, log = toConsole } = options;
  const check = tokenCheck(options);
  const read = issuerAt(issuer, clientId, undefined, options.fetch);
  const present = presents<Role>(options.roles ?? []);
  return async (sent, at) => {
    const { sub, organization } = await check(sent, at);
    return noting(log, async () => {
      const { configuration } = await read();
      let says: Record<string, unknown>;
      try {
        says = await oidc.fetchUserInfo(configuration, bearer(sent), sub);
      } catch (error) {
        // Nothing of the error goes on: it can hold what was read.
        if (error instanceof oidc.WWWAuthenticateChallengeError && error.status === 401) {
          throw new HallkeepError("token", "The sign-in that this token is of has ended. Sign in again.");
        }
        throw new HallkeepError("unavailable", "Hallkeep did not say who this is. Try again in a moment.");
      }
      const found = told(sub, organization.id, says);
      if (!found) throw new HallkeepError("token", "Hallkeep answered for another organization than the token is for. Sign in again.");
      return present(found);
    });
  };
}
