import { theDate } from "../../when.ts";
import { words } from "./Certificate.words.ts";
import { activeOf, isTurnedBack, type Login, owedOf } from "./keys.ts";

/** How it is with the certificate, in a line of the settings. Nothing where there is none. */
export const certificateNow = (login: Login): string | undefined => {
  const certificate = activeOf(login)?.certificate;
  if (certificate === undefined) return undefined;
  const owed = owedOf(login);
  if (owed?.what === "one closed") return words.oneClosedNow;
  if (certificate === null || owed?.what === "closed") return words.closedNow;
  if (owed?.what === "ends") return words.endsNow(theDate(owed.at), owed.over);
  const staying = login.apps_staying.length;
  if (staying === 0) return words.goodNow(theDate(certificate.ends_at));
  return isTurnedBack(login) ? words.twoNow : words.stayingNow(staying);
};
