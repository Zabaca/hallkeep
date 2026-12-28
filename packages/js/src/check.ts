// Checking an access token in an API, with Hallkeep's keys and without asking it.

import { errors, jwtVerify } from "jose";
import { HallkeepError } from "./errors.ts";
import { ALGORITHMS, issuerAt } from "./issuer.ts";

export interface TokenCheckOptions {
  /** Hallkeep's public address, exactly as it is set there. */
  issuer: string;
  /** The client id of the app whose tokens this API takes. */
  clientId: string;
  fetch?: typeof globalThis.fetch;
}

/** Who a token is for, and what it was given. */
export interface TokenClaims {
  sub: string;
  scopes: string[];
  /** The sign-in that it came of. */
  sid?: string;
  expiresAt: Date;
}

/** Takes a request with `Authorization: Bearer <token>`, or the token itself. */
export type TokenCheck = (sent: Request | string) => Promise<TokenClaims>;

function bearer(sent: Request | string): string {
  if (typeof sent === "string") return sent;
  const found = /^Bearer +([^ ]+)$/i.exec(sent.headers.get("authorization") ?? "");
  if (!found?.[1]) {
    throw new HallkeepError("token", "There is no token. Send the header Authorization: Bearer <access token>.");
  }
  return found[1];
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
  if (error instanceof errors.JWKSTimeout || (error instanceof errors.JOSEError && error.code === "ERR_JOSE_GENERIC") || error instanceof TypeError) {
    return new HallkeepError("unavailable", `Hallkeep's keys could not be read from ${issuer}. Try again.`, { cause: error });
  }
  if (error instanceof errors.JOSEError) return say("The token cannot be checked against Hallkeep's keys. Send an access token as Hallkeep gave it.");
  return error as Error;
}

export function tokenCheck(options: TokenCheckOptions): TokenCheck {
  const { issuer, clientId } = options;
  if (!clientId) throw new HallkeepError("settings", "The clientId is missing. It is the app's client id in Hallkeep.");
  const read = issuerAt(issuer, clientId, undefined, options.fetch);
  return async (sent) => {
    const token = bearer(sent);
    const { keys } = await read();
    try {
      const { payload } = await jwtVerify(token, keys, {
        issuer,
        audience: clientId,
        // What makes it an access token (RFC 9068). An ID token is for the app and not for an API.
        typ: "at+jwt",
        algorithms: ALGORITHMS,
        requiredClaims: ["exp", "iat", "sub"],
        clockTolerance: 5,
      });
      const { sub, scope, sid, exp } = payload as { sub: string; scope?: unknown; sid?: unknown; exp: number };
      return {
        sub,
        scopes: typeof scope === "string" ? scope.split(" ").filter(Boolean) : [],
        ...(typeof sid === "string" ? { sid } : {}),
        expiresAt: new Date(exp * 1000),
      };
    } catch (error) {
      throw refused(error, issuer, clientId);
    }
  };
}
