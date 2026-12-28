import { type ReactNode, type RefObject, useContext, useEffect, useRef, useState } from "react";
import {
  ComboBox,
  ComboBoxStateContext,
  Header,
  Input,
  Label,
  ListBox,
  ListBoxItem,
  ListBoxSection,
  OverlayTriggerStateContext,
  Popover,
} from "react-aria-components";
import { Icon, type IconName } from "../kit/Icon.tsx";
import { ProblemView } from "../kit/ProblemView.tsx";
import { moveFocus } from "../lib/focus.ts";
import type { Load } from "../lib/load.ts";
import { words } from "./FindLine.words.ts";
import "../kit/Button.css";
import "./FindLine.css";

export interface Found {
  /** Unique among all the results shown together, across groups. */
  id: string;
  /** The thing's kind, or `job` for something that can be done. */
  kind: IconName;
  title: string;
  /** Such as "Person", beside the title. */
  note?: string | undefined;
  /** What choosing it does, such as "Nothing happens before you confirm." */
  detail?: string | undefined;
}

export interface FoundGroup {
  title: string;
  items: Found[];
  /** Whether these could not be looked through. */
  missed?: boolean | undefined;
}

/**
 * Opens for a press, for `/`, which presses it, and once what was typed has been looked for. Not for
 * the keyboard that only passes by: to open is to say how much there is, and to take the rest of the
 * page away from a screen reader. Nor before there is something to say.
 */
const Line = ({
  input,
  looking,
}: {
  input: RefObject<HTMLInputElement | null>;
  looking: boolean;
}) => {
  const state = useContext(ComboBoxStateContext);
  /** What was typed when this last saw to it. */
  const seen = useRef("");
  useEffect(() => {
    if (state === null || looking || state.inputValue === seen.current) return;
    seen.current = state.inputValue;
    if (state.isOpen || state.inputValue === "") return;
    if (document.activeElement === input.current) state.open(null, "input");
  });
  return (
    <Input
      ref={input}
      placeholder={words.placeholder}
      onClick={() => state?.open(null, "manual")}
    />
  );
};

/**
 * React Aria closes a list like this one when the page moves under it, as it does while Home is
 * still filling, and nothing opens it again for whoever has typed it all. The field stays where it
 * is, in the bar or by the thumb, so the list stays too. While the field has the focus the move of
 * the page is all that asks this to close: Escape and going elsewhere are the field's to see to.
 */
const Stays = ({
  input,
  children,
}: {
  input: RefObject<HTMLInputElement | null>;
  children: ReactNode;
}) => {
  const state = useContext(OverlayTriggerStateContext);
  if (state === null) return children;
  const close = () => {
    if (document.activeElement !== input.current) state.close();
  };
  return (
    <OverlayTriggerStateContext.Provider value={{ ...state, close }}>
      {children}
    </OverlayTriggerStateContext.Provider>
  );
};

/**
 * The one line that finds people, apps, groups and entries, and offers what a person may do.
 * The caller does the finding; this gives it the look and the keys: `/` to get there, the
 * arrows to move, Enter to choose, Escape to leave. It never acts on Enter alone, and what
 * it cannot match it says.
 */
export const FindLine = ({
  query,
  onQuery,
  results,
  onChoose,
}: {
  query: string;
  onQuery: (query: string) => void;
  results: Load<FoundGroup[]>;
  onChoose: (found: Found) => void;
}) => {
  const input = useRef<HTMLInputElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState<number>();
  const groups = results.state === "ready" ? results.value.filter((g) => g.items.length > 0) : [];
  const missed = results.state === "ready" ? results.value.filter((g) => g.missed) : [];
  // While the next is looked for, what was there stays, so that how much there is does not change.
  const [open, setOpen] = useState(false);
  const stays = useRef<FoundGroup[]>([]);
  if (results.state !== "loading" || !open) stays.current = groups;
  const looking = results.state === "loading";
  const shown = stays.current;
  const found = new Map(shown.flatMap((g) => g.items.map((item) => [item.id, item])));

  // A list is placed once, on the page and not on the window: each move of the page places it again.
  const [moved, setMoved] = useState(0);
  useEffect(() => {
    if (!open) return;
    const follow = () => setMoved(window.scrollY);
    follow();
    window.addEventListener("scroll", follow, { passive: true });
    return () => window.removeEventListener("scroll", follow);
  }, [open]);

  useEffect(() => {
    const listen = (event: KeyboardEvent) => {
      if (event.key !== "/" || event.metaKey || event.ctrlKey || event.defaultPrevented) return;
      const at = event.target as HTMLElement;
      if (at.closest("input, textarea, select, [contenteditable], [role=dialog]")) return;
      event.preventDefault();
      moveFocus(input.current);
      input.current?.click();
    };
    document.addEventListener("keydown", listen);
    return () => document.removeEventListener("keydown", listen);
  }, []);

  return (
    <ComboBox
      className="find"
      inputValue={query}
      onInputChange={onQuery}
      selectedKey={null}
      onSelectionChange={(key) => {
        const chosen = key === null ? undefined : found.get(String(key));
        if (chosen === undefined) return;
        onQuery("");
        input.current?.blur();
        onChoose(chosen);
      }}
      // Typing does not open it: that waits for what was typed to have been looked for.
      menuTrigger="manual"
      // The results are as wide as the whole line; React Aria would measure the input alone.
      onOpenChange={(next) => {
        setOpen(next);
        if (next) setWidth(box.current?.offsetWidth);
      }}
      // The caller has already done the finding, so nothing is filtered out again here.
      defaultFilter={() => true}
      allowsCustomValue
      allowsEmptyCollection={!looking || shown.length > 0}
    >
      <Label className="visually-hidden">{words.label}</Label>
      <div className="find-box" ref={box}>
        <Icon name="find" />
        <Line input={input} looking={looking && query !== ""} />
        {looking && query !== "" ? (
          <span className="spinner" aria-hidden="true" />
        ) : (
          <span className="find-key" aria-hidden="true">
            /
          </span>
        )}
      </div>
      <Stays input={input}>
        <Popover
          className="popover found"
          triggerRef={box}
          placement="bottom start"
          offset={6}
          // Too little to see, and enough to have it placed again.
          crossOffset={moved / 1_000_000}
          style={width === undefined ? {} : { width }}
        >
          <ListBox
            className="found-list"
            renderEmptyState={() => (
              <div className="found-none">
                {results.state === "failed" ? (
                  <ProblemView problem={results.problem} onRetry={results.retry} />
                ) : (
                  <p>{missed.length > 0 ? words.noneInRest : words.none}</p>
                )}
              </div>
            )}
          >
            {shown.map((group) => (
              <ListBoxSection key={group.title} id={group.title}>
                <Header>{group.title}</Header>
                {group.items.map((item) => (
                  <ListBoxItem
                    key={item.id}
                    id={item.id}
                    textValue={item.title}
                    className="found-item"
                  >
                    <Icon name={item.kind} />
                    <strong>{item.title}</strong>
                    <span className="found-note">{item.note}</span>
                    {item.detail !== undefined && (
                      <span className="found-detail">{item.detail}</span>
                    )}
                  </ListBoxItem>
                ))}
              </ListBoxSection>
            ))}
          </ListBox>
          {missed.length > 0 && (
            <p className="found-missed" role="status">
              {words.missed(missed.map((group) => group.title))}
            </p>
          )}
        </Popover>
      </Stays>
    </ComboBox>
  );
};
