import { useEffect, useRef, useState } from "react";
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

/** What other organizations offer to open to this one. Not there while there is nothing. */
export const Offers = ({ of }: { of: Load<Offer[]> }) => {
  const [refused, setRefused] = useState<Offer>();
  const said = useRef<HTMLParagraphElement>(null);
  useEffect(() => {
    // The button that was pressed is gone with the offer.
    if (refused !== undefined) moveFocus(said.current);
  }, [refused]);
  const none = of.state === "loading" || (of.state === "ready" && of.value.length === 0);
  if (none && refused === undefined) return null;
  return (
    <Section title={words.title}>
      {refused !== undefined && (
        <p ref={said} tabIndex={-1} className="named">
          {words.refuse.done(refused.from, refused.app.title)}
        </p>
      )}
      {!none && (
        <Loaded of={of} what={words.what} empty={{ title: words.title }} rows={1}>
          {(offers) => (
            <ul className="asks" aria-label={words.title}>
              {offers.map((offer) => (
                <One key={offer.id} offer={offer} all={offers} onRefused={setRefused} />
              ))}
            </ul>
          )}
        </Loaded>
      )}
    </Section>
  );
};

const One = ({
  offer,
  all,
  onRefused,
}: {
  offer: Offer;
  all: Offer[];
  onRefused: (offer: Offer) => void;
}) => {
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
      {may && <Choice offer={offer} all={all} onRefused={onRefused} />}
    </li>
  );
};

const Choice = ({
  offer,
  all,
  onRefused,
}: {
  offer: Offer;
  all: Offer[];
  onRefused: (offer: Offer) => void;
}) => {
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
          from === null || alike.length === 0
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
            onRefused(offer);
            gone();
            readAgain();
          },
        }}
        no={text.no}
      />
    </ActionButton>
  );
};
