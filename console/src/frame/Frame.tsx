import { type ReactNode, useSyncExternalStore } from "react";
import {
  Button,
  Header,
  Menu,
  MenuItem,
  MenuSection,
  MenuTrigger,
  Popover,
} from "react-aria-components";
import { useMedia } from "../lib/use-media.ts";
import { words } from "./Frame.words.ts";
import "./Frame.css";

/** Somewhere that a link in the bar leads. */
export interface Place {
  href: string;
  title: string;
  /** Said beside it, to tell apart two that are called the same. */
  note?: string | undefined;
}

/** Places under a heading, or without one where it is clear what they are. */
export interface Places {
  title?: string | undefined;
  places: readonly Place[];
}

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

const PlacesMenu = ({
  label,
  className,
  inside,
  groups,
  current,
}: {
  label: string;
  className: string;
  inside?: boolean;
  groups: readonly Places[];
  current: string | undefined;
}) => (
  <MenuTrigger>
    <Button className={className} data-current={inside === true || undefined}>
      {label}
    </Button>
    <Popover className="popover more-popover" placement="bottom end">
      <Menu className="menu" aria-label={label}>
        {groups.map((group) => (
          <MenuSection
            key={group.places[0]?.href}
            className="menu-section"
            {...(group.title === undefined ? { "aria-label": label } : {})}
          >
            {group.title !== undefined && <Header>{group.title}</Header>}
            {group.places.map((place) => (
              <MenuItem
                key={place.href}
                id={place.href}
                href={place.href}
                className="menu-item"
                aria-current={place.href === current ? "page" : undefined}
              >
                {place.title}
                {place.note !== undefined && <span className="soft"> {place.note}</span>}
              </MenuItem>
            ))}
          </MenuSection>
        ))}
      </Menu>
    </Popover>
  </MenuTrigger>
);

/**
 * The bar, the line that finds things and the page under them. The links are real links, so
 * that opening one in a new tab works; a router that takes them over does it around this.
 */
export const Frame = ({
  organization,
  under,
  home,
  me,
  bar,
  more = [],
  mine = [],
  current,
  find,
  notice,
  children,
}: {
  organization: string;
  /** Under the organization's name: whose customer it is. */
  under?: string | undefined;
  /** Where the organization's name leads. */
  home: string;
  me: string;
  /** What is always there, and what is behind More. */
  bar: readonly Place[];
  more?: readonly Place[];
  /** What is the reader's own: behind their name, or where there is no room for it, behind More. */
  mine?: readonly Places[];
  /** The `href` of the page that is open. */
  current?: string | undefined;
  /** The line: a `FindLine`, which the caller gives its results. */
  find?: ReactNode;
  /** About the whole page, under the bar. That they are offline goes before it. */
  notice?: ReactNode;
  children: ReactNode;
}) => {
  const online = useOnline();
  const narrow = useMedia("(max-width: 67.5rem)");
  const inMore = [
    ...(more.length === 0 ? [] : [{ places: more }]),
    ...(narrow ? mine.map((one) => ({ ...one, title: one.title ?? me })) : []),
  ];
  return (
    <div className="frame">
      <a className="skip" href="#main">
        {words.skip}
      </a>
      <header className="bar">
        <a
          className="brand"
          href={home}
          aria-label={words.home(under === undefined ? organization : `${organization} ${under}`)}
        >
          <Logo />
          <span>
            {organization} {under !== undefined && <small className="brand-under">{under}</small>}
          </span>
        </a>
        <nav className="nav" aria-label={words.nav}>
          {bar.map((place) => (
            <a
              key={place.href}
              href={place.href}
              aria-current={place.href === current ? "page" : undefined}
            >
              {place.title}
            </a>
          ))}
          {inMore.length > 0 && (
            <PlacesMenu
              label={words.more}
              className="nav-more"
              inside={more.some((place) => place.href === current)}
              groups={inMore}
              current={current}
            />
          )}
        </nav>
        <div className="bar-find">{find}</div>
        {!narrow &&
          (mine.length === 0 ? (
            <span className="me">{me}</span>
          ) : (
            <PlacesMenu label={me} className="me" groups={mine} current={current} />
          ))}
      </header>
      {/* Where the bar has room for the logo alone, whose customer this is stands here. */}
      {under !== undefined && (
        <p className="where">
          {organization} {under}
        </p>
      )}
      <p className="offline-banner" role="status">
        {online ? notice : words.offlineBanner}
      </p>
      <main id="main" tabIndex={-1}>
        {children}
      </main>
    </div>
  );
};
