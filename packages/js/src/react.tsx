"use client";
// For pages made with React. What is known here decides what is shown, and never what is allowed: anybody
// can change what their own browser says. The server asks `session` each time.

import { type AnchorHTMLAttributes, type ButtonHTMLAttributes, createContext, type ReactNode, useContext, useEffect, useMemo, useState } from "react";
import type { ForBrowser, Visitor } from "./browser.ts";

export type { ForBrowser, Visitor } from "./browser.ts";

const Context = createContext<ForBrowser | undefined>(undefined);

function useKnown(): ForBrowser {
  const known = useContext(Context);
  if (!known) throw new Error("There is no HallkeepProvider around this. Put one around the whole page.");
  return known;
}

/** Why a page is covered. */
export interface Covered {
  /** Who the page is for. */
  page: Visitor;
  /** Who is signed in in this browser by now, or null. */
  now: Visitor | null;
}

export interface HallkeepProviderProps {
  /** What `hallkeep.forBrowser(session)` gave on the server, for this page. */
  from: ForBrowser;
  /** What stands in place of the page once somebody else is there, or the same person at another
   * organization. Without it, a few words in English and the way back. */
  cover?: (covered: Covered) => ReactNode;
  children?: ReactNode;
}

/**
 * Goes around the whole page. Each time that somebody comes back to the tab it asks the app who is there:
 * a browser has one sign-in, and another tab may have gone over to another customer or signed out.
 */
export function HallkeepProvider({ from, cover = usual, children }: HallkeepProviderProps) {
  const [now, setNow] = useState(from);
  // A page that is given anew, as after a navigation in the browser, is of whom it says.
  // Held by its text: the same said again, in an object that is new each time, takes no cover away.
  const text = JSON.stringify(from);
  const [given, setGiven] = useState(text);
  if (given !== text) {
    setGiven(text);
    setNow(from);
  }

  const { base } = from;
  useEffect(() => {
    let asking: AbortController | undefined;
    async function ask() {
      if (document.visibilityState !== "visible") return;
      // The newest question counts: an answer that is still on its way, or never comes, is of before.
      asking?.abort();
      asking = new AbortController();
      try {
        const answer = await fetch(`${base}/me`, { headers: { accept: "application/json" }, cache: "no-store", signal: asking.signal });
        // No answer says nothing about who is there, so the page stays. The server refuses what is wrong.
        if (!answer.ok) return;
        const said: unknown = await answer.json();
        if (isForBrowser(said)) setNow(said);
      } catch {
        // The same.
      }
    }
    const back = (event: PageTransitionEvent) => {
      if (event.persisted) void ask();
    };
    // Or it reads the page again from what it kept, as it was then: that is no page that was kept whole.
    const [came] = performance.getEntriesByType("navigation") as PerformanceNavigationTiming[];
    if (came?.type === "back_forward") void ask();
    window.addEventListener("focus", ask);
    window.addEventListener("pageshow", back);
    document.addEventListener("visibilitychange", ask);
    return () => {
      asking?.abort();
      window.removeEventListener("focus", ask);
      window.removeEventListener("pageshow", back);
      document.removeEventListener("visibilitychange", ask);
    };
  }, [base, text]);

  const page = from.visitor;
  const isTheirs = page?.person.sub === now.visitor?.person.sub;
  const isCovered = !isTheirs || page?.organization.id !== now.visitor?.organization.id;
  // Under a cover the page stays what it was, and is not told of the other organization.
  const known = isCovered ? from : now;
  return (
    <Context.Provider value={known}>
      {isCovered && page && cover({ page, now: now.visitor })}
      {/* Of the same person it is only hidden, so what they typed is there when they come back to this
          organization. Of anybody else nothing is left. */}
      {(isTheirs || !page) && <div {...(isCovered && page ? AWAY : {})}>{children}</div>}
    </Context.Provider>
  );
}

/** Something between the browser and the app can answer in its place: that is no word on who is there. */
function isForBrowser(said: unknown): said is ForBrowser {
  const { visitor, named } = (said ?? {}) as Partial<ForBrowser>;
  if (!Array.isArray(named)) return false;
  return visitor === null || (typeof visitor?.person?.sub === "string" && typeof visitor.organization?.id === "string" && Array.isArray(visitor.roles));
}

/** Said twice, since a style sheet that says how every `div` is shown has the last word over `hidden`. */
const AWAY = { hidden: true, style: { display: "none" } };

/** What had the focus is hidden or gone, so the next Tab would begin anywhere. From here it is on the first
 * way on. */
const goTo = (heading: HTMLElement | null) => heading?.focus();

function usual({ page, now }: Covered): ReactNode {
  const here = `${window.location.pathname}${window.location.search}`;
  const { id, title } = page.organization;
  if (!now) {
    return (
      <main>
        <div role="alert">
          <h1 tabIndex={-1} ref={goTo}>
            You are signed out
          </h1>
        </div>
        <p>
          <SignIn returnTo={here} organization={id}>
            Sign in at {title}
          </SignIn>
        </p>
      </main>
    );
  }
  const isTheirs = now.person.sub === page.person.sub;
  return (
    <main>
      <div role="alert">
        <h1 tabIndex={-1} ref={goTo}>
          {isTheirs ? "You are" : "Somebody else is signed in now,"} at {now.organization.title}
        </h1>
        <p>This page is of {title}.</p>
      </div>
      {isTheirs && (
        <SwitchOrganization returnTo={here} organization={id}>
          Go back to {title}
        </SwitchOrganization>
      )}
      <p>
        <a href="/">Go on at {now.organization.title}</a>
      </p>
    </main>
  );
}

/** Somebody at one organization, in a page. */
export interface BrowserSession<Role extends string = string> extends Visitor<Role> {
  /** Whether to show what this role is for. The server looks at the role itself where something is done. */
  hasRole(role: Role): boolean;
}

/** Who the page is for, or null for whoever is not signed in. Their roles are as of the last time that they
 * came to the tab. */
export function useSession<Role extends string = string>(): BrowserSession<Role> | null {
  const { visitor, named } = useKnown() as ForBrowser<Role>;
  return useMemo(
    () =>
      visitor && {
        ...visitor,
        hasRole(role) {
          if (!named.includes(role)) throw new Error(`The page asks for the role ${role}, and the app does not name it in the roles of createHallkeep.`);
          return visitor.roles.includes(role);
        },
      },
    [visitor, named],
  );
}

/** Where to be after it, and at which organization. */
interface Leads {
  /** A path of this app. The front page without it. */
  returnTo?: string;
  /** The id of an organization. Without it, Hallkeep asks whoever has several. */
  organization?: string;
}

/** A link to sign in. */
export function SignIn({ returnTo, organization, children = "Sign in", ...more }: Leads & Omit<AnchorHTMLAttributes<HTMLAnchorElement>, "href">) {
  const { base } = useKnown();
  const query = new URLSearchParams();
  if (returnTo !== undefined) query.set("return_to", returnTo);
  if (organization !== undefined) query.set("organization", organization);
  return (
    <a {...more} href={`${base}/sign-in${query.size > 0 ? `?${query}` : ""}`}>
      {children}
    </a>
  );
}

type Button = Omit<ButtonHTMLAttributes<HTMLButtonElement>, "type" | "form" | "formAction" | "formMethod" | "name" | "value">;

/** A button that goes over to another organization. */
export function SwitchOrganization({ returnTo, organization, children = "Change organization", ...more }: Leads & Button) {
  const { base } = useKnown();
  return (
    <form method="post" action={`${base}/switch`}>
      {organization !== undefined && <input type="hidden" name="organization" value={organization} />}
      {returnTo !== undefined && <input type="hidden" name="return_to" value={returnTo} />}
      <button {...more}>{children}</button>
    </form>
  );
}

/** A button that signs out, here and at Hallkeep. */
export function SignOut({ children = "Sign out", ...more }: Button) {
  const { base } = useKnown();
  return (
    <form method="post" action={`${base}/sign-out`}>
      <button {...more}>{children}</button>
    </form>
  );
}
