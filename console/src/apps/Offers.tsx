import { type MouseEvent, type PointerEvent, useEffect, useRef, useState } from "react";
import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { readAgain, useInLists } from "../api/read.ts";
import { thingId } from "../app/areas.ts";
import { Section } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { ActionButton } from "../kit/Button.tsx";
import { Confirm } from "../kit/Confirm.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import { When } from "../kit/When.tsx";
import { moveFocus } from "../lib/focus.ts";
import type { Load } from "../lib/load.ts";
import { words } from "./Offers.words.ts";
import "../kit/Requests.css";
import "../kit/Waiting.css";
import "./apps.css";

type Offer = Answer<"get", "/offers">["items"][number];

/** For how long the list has to have stood as it is before a press can be meant for what is where. */
const MOMENT = 500;

/**
 * An offer that was answered goes, and the next one moves to where its buttons were. The second click of a
 * double click would answer that one. What is pressed in a dialog of the list comes through here too.
 */
const useStandsStill = (list: string | undefined) => {
  const before = useRef(list);
  const changed = useRef(Number.NEGATIVE_INFINITY);
  const isMeant = useRef(true);
  useEffect(() => {
    const last = before.current;
    before.current = list;
    // Where nothing stood before, nothing was pressed.
    if (last === undefined || last === list) return;
    changed.current = performance.now();
  }, [list]);
  const standsStill = () => performance.now() - changed.current >= MOMENT;
  return {
    onPointerDownCapture: (event: PointerEvent) => {
      isMeant.current = standsStill();
      if (!isMeant.current) event.stopPropagation();
    },
    onClickCapture: (event: MouseEvent) => {
      const counts = isMeant.current && standsStill();
      // Each press by itself: a key or a screen reader presses without a pointer.
      isMeant.current = true;
      if (counts) return;
      event.preventDefault();
      event.stopPropagation();
    },
  };
};

/** What became of the last one, as an object, so that the same words twice are said twice. */
interface Said {
  words: string;
}

/** What other organizations offer to open to this one. Not there while there is nothing. */
export const Offers = ({ of }: { of: Load<Offer[]> }) => {
  const [said, setSaid] = useState<Said>();
  const line = useRef<HTMLParagraphElement>(null);
  const still = useStandsStill(
    of.state === "ready" ? of.value.map((offer) => offer.id).join() : undefined,
  );
  useEffect(() => {
    // The button that was pressed is gone with the offer.
    if (said !== undefined) moveFocus(line.current);
  }, [said]);
  const none = of.state === "loading" || (of.state === "ready" && of.value.length === 0);
  if (none && said === undefined) return null;
  return (
    <Section title={words.title}>
      {said !== undefined && (
        <p ref={line} tabIndex={-1} className="named">
          {said.words}
        </p>
      )}
      {!none && (
        <Loaded of={of} what={words.what} empty={{ title: words.title }} rows={1}>
          {(offers) => (
            <ul className="asks" aria-label={words.title} {...still}>
              {offers.map((offer) => (
                <One key={offer.id} offer={offer} all={offers} say={setSaid} />
              ))}
            </ul>
          )}
        </Loaded>
      )}
    </Section>
  );
};

interface Answered {
  offer: Offer;
  all: Offer[];
  say: (said: Said | undefined) => void;
}

const One = ({ offer, all, say }: Answered) => {
  const may = useOrganization().may("manage_apps");
  const { app, from } = offer;
  return (
    <li className={may ? "ask waiting" : "ask others"}>
      <p className="ask-sentence">{words.offers(from, app.title)}</p>
      {may && <p>{words.comes(from, app.title)}</p>}
      <p>{may ? words.names : words.others}</p>
      <p className="soft">
        {words.since} <When at={offer.created_at} />
      </p>
      {may && <Choice offer={offer} all={all} say={say} />}
    </li>
  );
};

const Choice = ({ offer, all, say }: Answered) => {
  const api = useApi();
  const inLists = useInLists();
  const { show } = useOpen();
  const { app, from } = offer;
  const text = words.refuse;
  const alike = all.filter((one) => one.id !== offer.id && one.from === from);
  const gone = () => inLists("/offers", (offers) => offers.filter((one) => one.id !== offer.id));
  return (
    <ActionButton
      tone="main"
      label={words.accept.label(app.title)}
      busyLabel={words.accept.busy}
      action={async () => {
        const { value } = await api.post("/offers/{offer}/accept", { offer: offer.id }, undefined);
        inLists("/apps-from-others", (apps) => [
          ...apps.filter((one) => one.id !== value.id),
          value,
        ]);
        gone();
        say(undefined);
        show(thingId("app-from-other", value.id));
        readAgain();
      }}
    >
      <Confirm
        trigger={text.trigger(app.title)}
        tone="plain"
        title={text.title(app.title)}
        lost={[
          text.offer(app.title),
          alike.length === 0
            ? text.all
            : text.allOf(
                from,
                alike.map((one) => one.app.title),
              ),
          text.day,
        ]}
        note={text.note}
        yes={{
          label: text.yes(app.title),
          busyLabel: text.busy,
          action: async () => {
            await api.remove("/offers/{offer}", { offer: offer.id });
            say({ words: text.done(from, app.title) });
            gone();
            readAgain();
          },
        }}
        no={text.no}
        onGone={() => say({ words: text.gone(from, app.title) })}
      />
    </ActionButton>
  );
};
