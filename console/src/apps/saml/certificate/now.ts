import { theDate } from "../../when.ts";
import { words } from "./Certificate.words.ts";
import { activeOf, type Login, owedOf } from "./keys.ts";

/** How it is with the certificate, in a line of the settings. Nothing where there is none. */
export const certificateNow = (login: Login): string | undefined => {
  const certificate = activeOf(login)?.certificate;
  if (certificate === undefined) return undefined;
  const owed = owedOf(login);
  if (certificate === null || owed?.what === "closed") return words.closedNow;
  if (owed?.what === "ends") return words.endsNow(theDate(owed.at));
  const staying = login.apps_staying.length;
  return staying > 0 ? words.stayingNow(staying) : words.goodNow(theDate(certificate.ends_at));
};
