import { useEffect, useRef } from "react";
import type { MyOrganization } from "../api/client.ts";
import { type Organization, OrganizationContext, organizationOf } from "../api/organization.ts";
import { useMe } from "../api/read.ts";
import { inOurWords } from "../api/words.ts";
import { Find } from "../find/Find.tsx";
import { Frame, type Places, useOnline } from "../frame/Frame.tsx";
import { DeadEnd, NotAllowed, NotFound, Offline } from "../frame/States.tsx";
import { Button, buttonClass } from "../kit/Button.tsx";
import { ProblemView } from "../kit/ProblemView.tsx";
import { followLinks, replaceAddress, usePath } from "../lib/address-bar.ts";
import type { Problem } from "../lib/problem.ts";
import { dropDraftsOfOthers } from "../save/kept.ts";
import { SessionOver } from "../session/SessionOver.tsx";
import { goSignIn } from "../session/sign-in.ts";
import { words } from "./App.words.ts";
import { addressIn, areas } from "./areas.ts";
import { Lazily } from "./lazily.tsx";
import "../frame/Beside.css";
import "../frame/States.css";

const LAST = "hallkeep:organization";
const signsIn = /^(not_signed_in|sign_in_missing)$/;

/** Who is signed in decides everything else, so nothing is shown before that is known. */
export const App = () => {
  const { load } = useMe();
  const online = useOnline();
  useEffect(followLinks, []);
  const signedOut = load.state === "failed" && signsIn.test(load.problem.code);
  useEffect(() => {
    if (signedOut) goSignIn();
  }, [signedOut]);

  if (load.state === "ready") return <Inside organizations={load.value.organizations} />;
  if (load.state === "loading" || signedOut) {
    return (
      <main id="main" className="visually-hidden" aria-busy="true">
        {words.loading}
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

const Inside = ({ organizations }: { organizations: readonly MyOrganization[] }) => {
  const path = usePath();
  const [, , named = "", ...within] = path.replace(/\/+$/, "").split("/");
  const asked = organizations.find((one) => one.name === named || one.id === named);
  const mine = asked ?? usualOf(organizations);
  const organization = mine === undefined ? undefined : organizationOf(mine);

  useEffect(() => {
    dropDraftsOfOthers(organizations.flatMap((one) => one.caller_id ?? []));
  }, [organizations]);
  useEffect(() => {
    if (named === "" && mine !== undefined) replaceAddress(addressIn(mine.name));
  }, [named, mine]);
  useEffect(() => {
    if (asked !== undefined) localStorage.setItem(LAST, asked.id);
  }, [asked]);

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
            places: others.map((one) => ({ href: addressIn(one.name), title: one.title })),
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
    <OrganizationContext value={organization}>
      <Pages
        organization={organization}
        within={asked === undefined && named !== "" ? undefined : within}
        places={places}
      />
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
      {signsIn.test(note.code) ? (
        <Button tone="go" onClick={goSignIn}>
          {words.signIn}
        </Button>
      ) : (
        <a className={buttonClass()} href="/apps">
          {words.mine}
        </a>
      )}
    </DeadEnd>
  );
};

const Pages = ({
  organization,
  within,
  places,
}: {
  organization: Organization;
  /** What the address names under the organization, or nothing when it names another one. */
  within: readonly string[] | undefined;
  places: readonly Places[];
}) => {
  const home = addressIn(organization.name);
  const named = within?.join("/");
  const area = areas.find((one) => one.path === named && one.screen !== undefined);
  const shown = areas.filter((one) => one.screen !== undefined && organization.may(one.needs));
  const linkTo = (one: (typeof shown)[number]) => ({
    href: addressIn(organization.name, one.path),
    title: one.title,
  });
  const inBar = shown.filter((one) => one.place === "bar");
  const inMore = shown.filter((one) => one.place === "more");
  // A menu of one is a click for nothing.
  const [bar, more] = inMore.length === 1 ? [[...inBar, ...inMore], []] : [inBar, inMore];

  // A page that was gone to begins at its beginning, for a screen reader and the keyboard too.
  const was = useRef(named);
  useEffect(() => {
    if (was.current === named) return;
    was.current = named;
    const beside = document.querySelector<HTMLElement>(".leaf-thing[tabindex]");
    (beside ?? document.getElementById("main"))?.focus({ preventScroll: true });
  }, [named]);

  const page = () => {
    if (area?.screen === undefined) return <NotFound home={home} />;
    if (!organization.may(area.needs)) return <NotAllowed organization={organization.title} />;
    return <Lazily key={area.path} load={area.screen} props={{}} what={area.title} whole />;
  };
  return (
    <Frame
      organization={organization.title}
      home={home}
      me={organization.caller.name}
      bar={bar.map(linkTo)}
      more={more.map(linkTo)}
      mine={places}
      current={area === undefined ? undefined : linkTo(area).href}
      find={<Find beside={area !== undefined} home={home} />}
    >
      {page()}
    </Frame>
  );
};
