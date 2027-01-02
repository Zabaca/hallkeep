import { useEffect, useRef, useState } from "react";
import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { readAgain, useAll, useInLists } from "../api/read.ts";
import { thingId } from "../app/areas.ts";
import { Section } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { ActionButton } from "../kit/Button.tsx";
import { Confirm } from "../kit/Confirm.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import { When } from "../kit/When.tsx";
import { moveFocus } from "../lib/focus.ts";
import type { Load } from "../lib/load.ts";
import { toProblem } from "../lib/problem.ts";
import { usePressedAnew } from "../lib/use-pressed-anew.ts";
import { words } from "./Offers.words.ts";
import "../kit/Requests.css";
import "../kit/Waiting.css";
import "./apps.css";

type Offer = Answer<"get", "/offers">["items"][number];

/** What became of the last one, as an object, so that the same words twice are said twice. */
interface Said {
  words: string;
}

/** So long a page waits for the offers, which stand above other things. One read that hangs holds no more. */
const WAITS = 3_000;

export const useOffers = () => {
  const of = useAll("/offers", {}).load;
  const [late, setLate] = useState(false);
  useEffect(() => {
    const timer = setTimeout(() => setLate(true), WAITS);
    return () => clearTimeout(timer);
  }, []);
  return { of, waits: of.state === "loading" && !late };
};

/** What other organizations offer to open to this one. Not there while there is nothing. */
export const Offers = ({ of }: { of: Load<Offer[]> }) => {
  const [said, setSaid] = useState<Said>();
  const line = useRef<HTMLParagraphElement>(null);
  /** How many were answered here. The rest move up then, to where the pointer still is. */
  const [answered, setAnswered] = useState(0);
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
            <ul className="asks" aria-label={words.title}>
              {offers.map((offer) => (
                <One
                  key={`${answered} ${offer.id}`}
                  offer={offer}
                  all={offers}
                  isInPlace={answered > 0}
                  onAnswered={(what) => {
                    setSaid(what);
                    setAnswered((before) => before + 1);
                  }}
                  onGone={setSaid}
                />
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
  /** With what is said of it, where nothing else shows that it was. */
  onAnswered: (said?: Said) => void;
  onGone: (said: Said) => void;
}

const One = ({ isInPlace, ...answered }: Answered & { isInPlace: boolean }) => {
  const sentence = useRef<HTMLParagraphElement>(null);
  const anew = usePressedAnew(isInPlace, sentence);
  const may = useOrganization().may("manage_apps");
  const { offer } = answered;
  const { app, from } = offer;
  return (
    <li className={may ? "ask waiting" : "ask others"} {...anew}>
      <p ref={sentence} className="ask-sentence">
        {words.offers(from, app.title)}
      </p>
      {may && <p>{words.comes(from, app.title)}</p>}
      <p>{may ? words.names : words.others}</p>
      <p className="soft">
        {words.since} <When at={offer.created_at} />
      </p>
      {may && <Choice {...answered} />}
    </li>
  );
};

const Choice = ({ offer, all, onAnswered, onGone }: Answered) => {
  const api = useApi();
  const inLists = useInLists();
  const { show } = useOpen();
  const { app, from } = offer;
  const text = words.refuse;
  const alike = all.filter((one) => one.id !== offer.id && one.from === from);
  const gone = () => inLists("/offers", (offers) => offers.filter((one) => one.id !== offer.id));
  /** One that is not there any more is said to be so, and what is there is read at once. */
  const unlessGone = async (answer: () => Promise<void>) => {
    try {
      await answer();
    } catch (thrown) {
      if (toProblem(thrown).code !== "offer_not_found") throw thrown;
      gone();
      onAnswered({ words: words.meanwhile(from, app.title) });
      readAgain();
    }
  };
  return (
    <ActionButton
      tone="main"
      label={words.accept.label(app.title)}
      busyLabel={words.accept.busy}
      action={() =>
        unlessGone(async () => {
          const path = "/offers/{offer}/accept";
          const { value } = await api.post(path, { offer: offer.id }, undefined);
          inLists("/apps-from-others", (apps) => [
            ...apps.filter((one) => one.id !== value.id),
            value,
          ]);
          gone();
          onAnswered();
          show(thingId("app-from-other", value.id));
          readAgain();
        })
      }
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
          action: () =>
            unlessGone(async () => {
              await api.remove("/offers/{offer}", { offer: offer.id });
              gone();
              onAnswered({ words: text.done(from, app.title) });
              readAgain();
            }),
        }}
        no={text.no}
        onGone={(isUnsure) =>
          onGone({ words: text[isUnsure ? "unsure" : "gone"](from, app.title) })
        }
      />
    </ActionButton>
  );
};
