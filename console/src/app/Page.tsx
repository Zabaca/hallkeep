import { type ComponentProps, type ReactNode, useEffect, useId } from "react";
import { useOrganization } from "../api/organization.ts";
import { Beside } from "../frame/Beside.tsx";
import { NotAllowed } from "../frame/States.tsx";
import { useOpen } from "../frame/use-open.ts";
import { Loaded } from "../kit/Loaded.tsx";
import { type Kind, Name } from "../kit/Name.tsx";
import type { Load } from "../lib/load.ts";
import { opens, thingId, thingOf } from "./areas.ts";
import { Lazily } from "./lazily.tsx";
import { words } from "./Page.words.ts";

/**
 * A page of the console: what is given, and beside it whatever `?open=` names, of any area. `other`
 * stands there while nothing is open.
 */
export const Page = ({
  title,
  other,
  children,
}: {
  /** Of the browser's tab, and where the way back leads. */
  title: string;
  other?: ReactNode;
  children: ReactNode;
}) => {
  const organization = useOrganization();
  const { open, close } = useOpen();
  const app = organization.customerOf?.title;
  const where = app === undefined ? organization.title : words.where(organization.title, app);
  useEffect(() => {
    document.title = words.tab(title, where);
  }, [title, where]);
  const thing = open === undefined ? undefined : thingOf(open);
  return (
    <Beside
      list={children}
      other={other}
      open={open}
      label={thing?.kind.title ?? words.nothing.title}
      back={title}
      onClose={close}
    >
      {thing === undefined ? (
        <div className="stack-tight">
          <h1>{words.nothing.title}</h1>
          <p>{words.nothing.detail}</p>
        </div>
      ) : organization.may(thing.kind.needs) ? (
        // The key keeps a form of one thing from being taken for that of the next.
        <Lazily
          key={open}
          load={thing.kind.part}
          props={{ id: thing.id }}
          what={thing.kind.title}
        />
      ) : (
        <NotAllowed organization={organization.title} />
      )}
    </Beside>
  );
};

/**
 * The heading of a page's list. A page has one first heading, which says which page it is: while
 * something is open beside the list, that is the name of what is open, and this one is a second.
 */
export const ListHeading = ({ className, ...props }: ComponentProps<"h1">) => {
  const beside = useOpen().open !== undefined;
  return beside ? (
    // It looks the same either way.
    <h2 {...props} className={className === undefined ? "as-h1" : `as-h1 ${className}`} />
  ) : (
    <h1 {...props} className={className} />
  );
};

/** The top of a page's list, with the button of what is done there most. */
export const PageHead = ({ title, children }: { title: string; children?: ReactNode }) => (
  <header className="section-head">
    <ListHeading>{title}</ListHeading>
    {children}
  </header>
);

/** What is beside the list: which kind of thing it is, its name, and all about it. */
export function Thing<T>({
  of,
  kind,
  title,
  under,
  children,
}: {
  of: Load<T>;
  /** "Group" */
  kind: string;
  title: (value: T) => string;
  under?: (value: T) => ReactNode;
  children: (value: T) => ReactNode;
}) {
  return (
    <Loaded of={of} what={kind}>
      {(value) => (
        <div className="stack">
          <header>
            <p className="soft">{kind}</p>
            <h1>{title(value)}</h1>
            {under !== undefined && <p className="soft">{under(value)}</p>}
          </header>
          {children(value)}
        </div>
      )}
    </Loaded>
  );
}

export const Section = ({
  title,
  aside,
  children,
}: {
  title: string;
  aside?: ReactNode;
  children: ReactNode;
}) => {
  const id = useId();
  return (
    <section className="stack-tight" aria-labelledby={id}>
      <header className="section-head">
        <h2 id={id}>{title}</h2>
        {aside}
      </header>
      {children}
    </section>
  );
};

/** A thing by its name. Pressing it opens it beside, when there is a page about it. */
export const Handle = ({ kind, id, name }: { kind: Kind; id: string; name: string }) => {
  const { show } = useOpen();
  const thing = thingId(kind, id);
  return opens(kind) ? (
    <Name kind={kind} name={name} thing={thing} onOpen={() => show(thing)} />
  ) : (
    <Name kind={kind} name={name} />
  );
};
