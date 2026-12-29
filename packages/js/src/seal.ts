// What the library hands to a browser or a store is encrypted with the app's secret (JWE, AES-256-GCM,
// by jose). Each kind is sealed as itself, so that one is never taken for another.

import { base64url, EncryptJWT, jwtDecrypt } from "jose";
import { HallkeepError } from "./errors.ts";

export type Kind = "hallkeep-begin" | "hallkeep-session" | "hallkeep-record";

export interface Sealer {
  seal(kind: Kind, data: unknown, seconds: number): Promise<string>;
  /** Undefined when it was not sealed here, was changed, is of another kind or has run out. */
  open<T>(kind: Kind, text: string): Promise<T | undefined>;
}

function bytes(secret: string): Uint8Array {
  const wrong = new HallkeepError("settings", "The secret has to be 32 random bytes or more, in base64. Make one with: openssl rand -base64 32");
  let read: Uint8Array;
  try {
    read = base64url.decode(secret.trim().replaceAll("+", "-").replaceAll("/", "_").replace(/=+$/, ""));
  } catch {
    throw wrong;
  }
  // Of 32 random bytes some 30 differ. One letter over and over is long enough too, and anybody's to guess.
  if (read.length < 32 || new Set(read).size < 16) throw wrong;
  return read;
}

export function sealer(secret: string): Sealer {
  const given = bytes(secret);
  let made: Promise<Uint8Array> | undefined;
  const key = () => (made ??= crypto.subtle.digest("SHA-256", given as BufferSource).then((hash) => new Uint8Array(hash)));
  return {
    async seal(kind, data, seconds) {
      return new EncryptJWT({ data })
        .setProtectedHeader({ alg: "dir", enc: "A256GCM", typ: kind })
        .setExpirationTime(Math.floor(Date.now() / 1000) + seconds)
        .encrypt(await key());
    },
    async open<T>(kind: Kind, text: string) {
      try {
        const { payload } = await jwtDecrypt(text, await key(), {
          typ: kind,
          keyManagementAlgorithms: ["dir"],
          contentEncryptionAlgorithms: ["A256GCM"],
          requiredClaims: ["exp"],
        });
        return payload.data as T;
      } catch {
        return undefined;
      }
    },
  };
}
