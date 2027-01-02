import { useEffect, useRef } from "react";
import { RouterProvider } from "react-aria-components";
import type { MyOrganization } from "../api/client.ts";
import { type Organization, OrganizationContext, organizationOf } from "../api/organization.ts";
import { readAgain, useMe, useOutOfDate } from "../api/read.ts";
import { inOurWords } from "../api/words.ts";
import { Find } from "../find/Find.tsx";
import { Frame, type Places, useOnline } from "../frame/Frame.tsx";
import { DeadEnd, NotAllowed, NotFound, Offline } from "../frame/States.tsx";
import { Button, buttonClass } from "../kit/Button.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import { ProblemView } from "../kit/ProblemView.tsx";
import { followLinks, goTo, replaceAddress, usePath } from "../lib/address-bar.ts";
import { moveFocus } from "../lib/focus.ts";
import { loading } from "../lib/load.ts";
import type { Problem } from "../lib/problem.ts";
import { dropDraftsOfOthers } from "../save/kept.ts";
import { SessionOver } from "../session/SessionOver.tsx";
import { goSignIn } from "../session/sign-in.ts";
import { useDrawnFor } from "../session/who.ts";
import { words } from "./App.words.ts";
import { addressIn, areas } from "./areas.ts";
import { Lazily } from "./lazily.tsx";
import { Unseen } from "./Unseen.tsx";
import "../frame/Beside.css";
import "../frame/States.css";

const LAST = "hallkeep:organization";
const signsIn = /^(not_signed_in|sign_in_missing)$/;
/** What the sign-in page can help with when they are signed in, but not as the organization asks. */
const signsInAnotherWay = /^(another_way|sign_in_method|second_step)_missing$/;

/** Who is signed in decides everything else, so nothing is shown before that is known. */
export const App = () => {
  const { load } = useMe();
  const online = useOnline();
  useEffect(followLinks, []);
  const signedOut = load.state === "failed" && signsIn.test(load.problem.code);
  useEffect(() => {
    if (signedOut) goSignIn();
  }, [signedOut]);

  if (load.state === "ready") {
    return (
      // Without this a link in a menu loads the whole console again.
      <RouterProvider navigate={goTo}>
        <Inside organizations={load.value.organizations} onePasskey={load.value.only_one_passkey} />
      </RouterProvider>
    );
  }
  if (load.state === "loading" || signedOut) {
    return (
      <main id="main" className="leaves alone starting">
        <div className="leaf">
          <Loaded of={loading} what={words.console}>
            {() => null}
          </Loaded>
        </div>
      </main>
    );
  }
  return (
    <main id="main">
      {online ? (
        <DeadEnd title={load.problem.title}>
          <ProblemView problem={{ ...load.problem, title: words.why }} onRetry={load.retry} />
        </DeadEnd>
      ) : (
        <Offline onRetry={() => load.retry?.()} />
      )}
    </main>
  );
};

/** Where someone who names no organization goes: where they were last, or where they can do most. */
const usualOf = (all: readonly MyOrganization[]): MyOrganization | undefined =>
  all.find((one) => one.id === localStorage.getItem(LAST) && one.permissions.includes("read")) ??
  all.find((one) => one.permissions.includes("read")) ??
  all[0];

const Inside = ({
  organizations: read,
  onePasskey,
}: {
  organizations: readonly MyOrganization[];
  onePasskey: boolean;
}) => {
  const organizations = useDrawnFor(read);
  const path = usePath();
  const [, , named = "", ...within] = path.replace(/\/+$/, "").split("/");
  const asked = organizations.find((one) => one.name === named || one.id === named);
  const mine = asked ?? usualOf(organizations);
  const organization = mine === undefined ? undefined : organizationOf(mine, onePasskey);

  useEffect(() => {
    dropDraftsOfOthers(organizations);
  }, [organizations]);
  useEffect(() => {
    // What was to be opened beside it stays in the address.
    if (named === "" && mine !== undefined) {
      replaceAddress(`${addressIn(mine.name)}${window.location.search}`);
    }
  }, [named, mine]);
  useEffect(() => {
    if (asked !== undefined) localStorage.setItem(LAST, asked.id);
  }, [asked]);

  // Of one that is not theirs, or is none, nothing is shown of another.
  if (named !== "" && asked === undefined && mine !== undefined) {
    return (
      <main id="main">
        <DeadEnd title={words.notYours.title}>
          <p>{words.notYours.detail}</p>
          <div className="buttons">
            <a className={buttonClass()} href="/apps">
              {words.mine}
            </a>
            <a className={buttonClass()} href={addressIn(mine.name)}>
              {words.notYours.to(mine.title)}
            </a>
          </div>
        </DeadEnd>
      </main>
    );
  }
  if (mine === undefined) {
    return (
      <main id="main">
        <NotAllowed organization={words.anyone} />
      </main>
    );
  }
  const others = organizations.filter((one) => one !== mine && one.role !== "member");
  const places: Places[] = [
    { places: [{ href: "/apps", title: words.mine }] },
    ...(others.length === 0
      ? []
      : [
          {
            title: words.others,
            places: others.map((one) => ({
              href: addressIn(one.name),
              title: one.title,
              note: one.customer_of?.title,
            })),
          },
        ]),
  ];
  if (organization === undefined || !organization.may("read")) {
    const [note] = mine.notes;
    return (
      <Frame
        organization={mine.title}
        home={addressIn(mine.name)}
        me={organization?.caller.name ?? words.me}
        bar={[]}
        mine={places}
      >
        {organization === undefined && note !== undefined ? (
          <Barred note={{ ...note, title: words.barred(mine.title) }} />
        ) : (
          <NotAllowed organization={mine.title} />
        )}
      </Frame>
    );
  }
  return (
    // Whoever else goes on here gets pages of their own, with nothing typed in them.
    <OrganizationContext key={organization.caller.id} value={organization}>
      <Pages organization={organization} within={within} places={places} />
      <SessionOver />
    </OrganizationContext>
  );
};

/** The organization asks for more than they have shown, or for them to sign in once more. */
const Barred = ({ note }: { note: Problem }) => {
  const { title, detail, fix } = inOurWords(note);
  return (
    <DeadEnd title={title}>
      <p>{detail}</p>
      {fix !== undefined && <p>{fix}</p>}
      <div className="buttons">
        {(signsIn.test(note.code) || signsInAnotherWay.test(note.code)) && (
          <Button tone="go" onClick={goSignIn}>
            {signsIn.test(note.code) ? words.signIn : words.anotherWay}
          </Button>
        )}
        <a className={buttonClass()} href="/apps">
          {words.mine}
        </a>
      </div>
    </DeadEnd>
  );
};

/** What is on screen stays when it cannot be read again, and then this says so. */
const OutOfDate = () =>
  useOutOfDate() ? (
    <>
      {words.outOfDate}{" "}
      <button type="button" className="link-button" onClick={() => readAgain()}>
        {words.readAgain}
      </button>
    </>
  ) : null;

const Pages = ({
  organization,
  within,
  places,
}: {
  organization: Organization;
  /** What the address names under the organization. */
  within: readonly string[];
  places: readonly Places[];
}) => {
  const home = addressIn(organization.name);
  const app = organization.customerOf?.title;
  // A customer's admin has no Home: their people stand there. The other pages keep their addresses.
  const named = within.join("/") || (app === undefined ? "" : "people");
  const area = areas.find((one) => one.path === named && one.screen !== undefined);
  const shown = areas.filter((one) => one.screen !== undefined && organization.may(one.needs));
  const linkTo = (one: (typeof shown)[number]) => ({
    href: addressIn(organization.name, one.path),
    title: (app === undefined ? undefined : one.customer?.title) ?? one.title,
  });
  const three = shown
    .filter((one) => one.customer !== undefined)
    .sort((a, b) => (a.customer?.order ?? 0) - (b.customer?.order ?? 0));
  const inBar = app === undefined ? shown.filter((one) => one.place === "bar") : three;
  const inMore = app === undefined ? shown.filter((one) => one.place === "more") : [];
  // A menu of one is a click for nothing.
  const [bar, more] = inMore.length === 1 ? [[...inBar, ...inMore], []] : [inBar, inMore];

  // A page that was gone to begins at its beginning, for a screen reader and the keyboard too.
  const was = useRef(named);
  useEffect(() => {
    if (was.current === named) return;
    was.current = named;
    const beside = document.querySelector<HTMLElement>(".leaf-thing[tabindex]");
    moveFocus(beside ?? document.getElementById("main"), { preventScroll: true });
  }, [named]);

  const page = () => {
    if (area?.screen === undefined) return <NotFound home={home} />;
    if (!organization.may(area.needs)) return <NotAllowed organization={organization.title} />;
    return <Lazily key={area.path} load={area.screen} props={{}} what={area.title} whole />;
  };
  return (
    <Frame
      organization={organization.title}
      under={app === undefined ? undefined : words.inApp(app)}
      home={home}
      me={organization.caller.name}
      bar={bar.map(linkTo)}
      more={more.map(linkTo)}
      mine={places}
      current={area === undefined ? undefined : linkTo(area).href}
      notice={<OutOfDate />}
      find={<Find beside={area !== undefined} home={home} />}
    >
      <Unseen />
      {page()}
    </Frame>
  );
};
