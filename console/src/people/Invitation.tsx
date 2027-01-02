import { useEffect, useRef, useState } from "react";
import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { readAgain, useRead } from "../api/read.ts";
import { thingId } from "../app/areas.ts";
import { Section, Thing } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { ActionButton, Button } from "../kit/Button.tsx";
import { Confirm } from "../kit/Confirm.tsx";
import { SecretOnce } from "../kit/SecretOnce.tsx";
import { moveFocus } from "../lib/focus.ts";
import { ProblemError } from "../lib/problem.ts";
import { say } from "../lib/say.ts";
import { useForMaker } from "../save/unseen.ts";
import { words } from "./Invitation.words.ts";
import { moment, until } from "./moment.ts";
import { inReach } from "./roles.ts";
import { words as shared } from "./shared.words.ts";
import "./people.css";

type Shown = Answer<"get", "/invitations/{invitation}">;
type Made = Answer<"post", "/invitations/{invitation}/send-again">;

export default function Invitation({ id }: { id: string }) {
  const invitation = useRead("/invitations/{invitation}", { invitation: id });
  return (
    <Thing
      of={invitation.load}
      kind={words.kind}
      title={(it) => it.name ?? it.address}
      under={(it) => (it.name === null ? undefined : it.address)}
    >
      {(it) => <Inside it={it} />}
    </Thing>
  );
}

/** What this moment needs: a link or a letter, until when, and the way to another. */
const Inside = ({ it }: { it: Shown }) => {
  const api = useApi();
  const organization = useOrganization();
  const forMaker = useForMaker();
  const { show, close } = useOpen();
  const [made, setMade] = useState<Made>();
  const [kept, setKept] = useState(false);
  const mail = useRead("/mail", {});
  // The button that was pressed is gone, so the focus goes to what came of it.
  const came = useRef<HTMLParagraphElement>(null);
  const savedLine = useRef<HTMLParagraphElement>(null);
  useEffect(() => {
    if (made !== undefined) moveFocus(came.current);
    if (made?.link === null) say(words.sentNow(made.address));
  }, [made]);
  useEffect(() => {
    if (kept) moveFocus(savedLine.current);
  }, [kept]);
  const may = organization.may("manage_people") && inReach(organization.role, [it.role]);
  const canSend = mail.load.state === "ready" && mail.load.value.through !== "nothing";
  const open = it.state === "open" || it.state === "suspended";
  const byAgent = it.made_by.kind === "agent" && it.letter === null;

  const again = async (send: boolean) => {
    const params = { invitation: it.id };
    const answer = await api.post("/invitations/{invitation}/send-again", params, { send });
    const made = forMaker(answer.value, "link", { invitation: answer.value.id });
    // With nobody there to hand it on, the page stays as it was. Who asked is told once they are back.
    if (!made.unseen) {
      setKept(false);
      setMade(made);
    }
    readAgain();
  };

  if (made !== undefined) {
    // The new invitation is another one. This page stays until the link is saved.
    const next = () => show(thingId("invitation", made.id));
    return (
      <div className="stack">
        {made.link === null ? (
          <p ref={came} tabIndex={-1}>
            {words.sentNow(made.address)}
          </p>
        ) : (
          <>
            <p ref={came} tabIndex={-1}>
              {words.passOn}
            </p>
            {kept ? (
              <p ref={savedLine} tabIndex={-1}>
                {words.saved}
              </p>
            ) : (
              <SecretOnce label={words.link} value={made.link} onKept={() => setKept(true)} />
            )}
          </>
        )}
        <p className="soft">{words.works(until(made.expires_at))}</p>
        <div className="buttons">
          <Button onClick={next}>{words.openNew}</Button>
        </div>
      </div>
    );
  }

  const newLink = (tone: "go" | "plain") => (
    <ActionButton
      tone={tone}
      label={words.newLink}
      busyLabel={words.making}
      action={() => again(false)}
    />
  );

  return (
    <>
      <div className="stack-tight">
        {it.state === "open" && it.letter?.state === "sent" && it.letter.sent_at !== null && (
          <p>{words.sent(it.address, moment(it.letter.sent_at))}</p>
        )}
        {it.state === "open" && it.letter?.state === "waiting" && (
          <p>{words.waiting(it.address)}</p>
        )}
        {it.state === "open" && it.letter === null && (
          <p>{byAgent ? words.byAgent(it.made_by.name ?? words.someone) : words.byHand}</p>
        )}
        {it.letter?.state === "not_sent" && <p className="bad">{words.notSent}</p>}
        {it.letter?.why != null && <p>{it.letter.why}</p>}
        {it.why !== null && <p>{it.why}</p>}
        {it.state === "open" && <p>{words.works(until(it.expires_at))}</p>}
        {it.state === "expired" && <p>{words.expired(moment(it.expires_at))}</p>}
        {it.state === "ended" && it.over_at !== null && <p>{words.ended(moment(it.over_at))}</p>}
        {it.state === "accepted" && it.over_at !== null && (
          <>
            <p>{words.accepted(moment(it.over_at))}</p>
            <ActionButton
              label={words.openPerson}
              busyLabel={words.making}
              action={async () => {
                const { value } = await api.get("/people", {}, { address: it.address });
                const [person] = value.items;
                if (person === undefined) {
                  throw new ProblemError({ code: "person_not_found", title: "", detail: "" });
                }
                show(thingId("person", person.id));
              }}
            />
          </>
        )}

        {may && it.state === "suspended" && (
          <ActionButton
            tone="go"
            label={words.sendAgain}
            busyLabel={words.sending}
            action={() => again(canSend)}
          />
        )}
        {/* The accent for what waits: a letter that did not go, or an agent's invitation. */}
        {may &&
          it.state === "open" &&
          newLink(it.letter?.state === "not_sent" || byAgent ? "go" : "plain")}
        {may && it.state === "open" && canSend && (
          <ActionButton
            label={it.letter === null ? words.send : words.sendAgain}
            busyLabel={words.sending}
            action={() => again(true)}
          />
        )}
        {may && open && <p className="help">{words.newLinkHelp}</p>}
        {may && it.state === "expired" && (
          <>
            {canSend && (
              <ActionButton
                tone="main"
                label={words.sendAnew}
                busyLabel={words.sending}
                action={() => again(true)}
              />
            )}
            {newLink("plain")}
          </>
        )}
      </div>

      <Section title={words.gets.title}>
        {it.role !== "member" && <p>{words.gets.role(shared.roles[it.role])}</p>}
        {it.app !== null && <p>{words.gets.app(it.app.title)}</p>}
        <p hidden={it.app !== null && it.groups.length === 0}>
          {it.groups.length === 0
            ? words.gets.nothing
            : words.gets.groups(
                it.groups.map((group) => group.title),
                shared.list(it.groups.map((group) => group.title)),
              )}
        </p>
        <p className="soft">
          {words.by(
            it.made_by.id === organization.caller.id
              ? words.you
              : (it.made_by.name ?? words.someone),
            moment(it.created_at),
          )}
        </p>
      </Section>

      {may && open && (
        <div className="buttons">
          <Confirm
            trigger={words.end.trigger}
            title={words.end.title(it.name ?? it.address)}
            lost={[words.end.lost]}
            yes={{
              label: words.end.yes,
              busyLabel: words.end.busy,
              action: async () => {
                await api.remove("/invitations/{invitation}", { invitation: it.id });
                close();
                readAgain();
              },
            }}
            no={words.end.no}
          />
        </div>
      )}
    </>
  );
};
