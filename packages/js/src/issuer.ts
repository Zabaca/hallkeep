// Where Hallkeep says everything is, and its keys. Read when first needed, and kept.

import { createRemoteJWKSet, customFetch as keysFetch, type JWTVerifyGetKey } from "jose";
import * as oidc from "openid-client";
import { isPlain, issuerAddress } from "./address.ts";
import { HallkeepError } from "./errors.ts";

/** How long Hallkeep has to answer. Twice this is less than the 30 seconds in which it gives the same
 * answer to a refresh that is sent again. */
const SECONDS = 10;

export interface Issuer {
  configuration: oidc.Configuration;
  keys: JWTVerifyGetKey;
}

export function issuerAt(
  issuer: string,
  clientId: string,
  clientSecret: string | undefined,
  fetch: typeof globalThis.fetch | undefined,
): () => Promise<Issuer> {
  const address = issuerAddress(issuer);
  const send = fetch ?? ((...args: Parameters<typeof globalThis.fetch>) => globalThis.fetch(...args));

  async function read(): Promise<Issuer> {
    let configuration: oidc.Configuration;
    try {
      configuration = await oidc.discovery(
        address,
        clientId,
        undefined,
        clientSecret === undefined ? oidc.None() : oidc.ClientSecretBasic(clientSecret),
        {
          timeout: SECONDS,
          [oidc.customFetch]: send as oidc.CustomFetch,
          ...(isPlain(address) ? { execute: [oidc.allowInsecureRequests] } : {}),
        },
      );
    } catch (cause) {
      throw new HallkeepError("unavailable", `Hallkeep did not answer at ${issuer}. Check that it runs and that the issuer is its public address.`, { cause });
    }
    const said = configuration.serverMetadata();
    // openid-client holds two addresses against each other as URLs. The issuer is a text, and one that
    // differs by a letter is another.
    if (said.issuer !== issuer) {
      throw new HallkeepError("settings", `Hallkeep at ${issuer} says that its issuer is ${said.issuer}. Give exactly that as the issuer.`);
    }
    if (!said.jwks_uri) {
      throw new HallkeepError("settings", `${issuer} names no keys. Give the issuer of a Hallkeep.`);
    }
    // The ID token's signature is checked too, though it comes straight from Hallkeep.
    oidc.enableNonRepudiationChecks(configuration);
    const keys = createRemoteJWKSet(new URL(said.jwks_uri), {
      timeoutDuration: SECONDS * 1000,
      [keysFetch]: send,
    });
    return { configuration, keys };
  }

  // The answer is kept, and not the asking for it: on Workers, what one request began never comes to
  // another that waits for it, once the first has ended. Those that come before it is known each ask.
  let known: Issuer | undefined;
  return async () => (known ??= await read());
}

/** The algorithms that Hallkeep signs with. */
export const ALGORITHMS = ["RS256", "ES256"];
