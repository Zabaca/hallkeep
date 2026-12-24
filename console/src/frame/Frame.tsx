import { type ReactNode, useSyncExternalStore } from "react";
import { Button, Menu, MenuItem, MenuTrigger, Popover } from "react-aria-components";
import { words } from "./Frame.words.ts";
import "./Frame.css";

export type Section = "home" | "apps" | "people" | "groups" | "agents" | "rules" | "audit";

const main = ["home", "apps", "people"] as const;
const more = ["groups", "agents", "rules", "audit"] as const;

export const paths: Record<Section, string> = {
  home: "/",
  apps: "/apps",
  people: "/people",
  groups: "/groups",
  agents: "/agents",
  rules: "/sign-in-rules",
  audit: "/audit",
};

const subscribe = (changed: () => void) => {
  window.addEventListener("online", changed);
  window.addEventListener("offline", changed);
  return () => {
    window.removeEventListener("online", changed);
    window.removeEventListener("offline", changed);
  };
};

export const useOnline = () => useSyncExternalStore(subscribe, () => navigator.onLine);

/** Two leaves, one of them the accent: half the logo is the only other use of that colour. */
const Logo = () => (
  <svg className="logo" viewBox="0 0 30 24" aria-hidden="true" focusable="false">
    <path d="M2 5a4 4 0 0 1 4-4h8v22H6a4 4 0 0 1-4-4z" fill="var(--ink)" />
    <path d="M16 1h8a4 4 0 0 1 4 4v14a4 4 0 0 1-4 4h-8z" fill="var(--accent)" />
  </svg>
);

/**
 * The bar, the line that finds things and the page under them. The links are real links, so
 * that opening one in a new tab works; a router that takes them over does it around this.
 */
export const Frame = ({
  organization,
  me,
  current,
  find,
  children,
}: {
  organization: string;
  me: string;
  current?: Section | undefined;
  /** The line: a `FindLine`, which the caller gives its results. */
  find?: ReactNode;
  children: ReactNode;
}) => {
  const online = useOnline();
  const inMore = more.find((s) => s === current);
  return (
    <div className="frame">
      <a className="skip" href="#main">
        {words.skip}
      </a>
      <header className="bar">
        <a className="brand" href={paths.home} aria-label={words.home(organization)}>
          <Logo />
          <span>{organization}</span>
        </a>
        <nav className="nav" aria-label={words.nav}>
          {main.map((section) => (
            <a
              key={section}
              href={paths[section]}
              aria-current={section === current ? "page" : undefined}
            >
              {words.section[section]}
            </a>
          ))}
          <MenuTrigger>
            <Button className="nav-more" data-current={inMore !== undefined || undefined}>
              {words.more}
            </Button>
            <Popover className="popover more-popover" placement="bottom end">
              <Menu className="menu">
                {more.map((section) => (
                  <MenuItem
                    key={section}
                    id={section}
                    href={paths[section]}
                    className="menu-item"
                    aria-current={section === current ? "page" : undefined}
                  >
                    {words.section[section]}
                  </MenuItem>
                ))}
              </Menu>
            </Popover>
          </MenuTrigger>
        </nav>
        <div className="bar-find">{find}</div>
        <span className="me">{me}</span>
      </header>
      <p className="offline-banner" role="status">
        {online ? "" : words.offlineBanner}
      </p>
      <main id="main" tabIndex={-1}>
        {children}
      </main>
    </div>
  );
};
