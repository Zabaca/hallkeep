import {
  type ComponentProps,
  createContext,
  type RefObject,
  useContext,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { moveFocus } from "../lib/focus.ts";
import { MOMENT, usePresses } from "../lib/use-pressed-anew.ts";

const Rest = createContext<{ rests: boolean; takes: RefObject<boolean> } | undefined>(undefined);
const always = { current: true };

/**
 * Each line, and where it lies on the page however far that is scrolled. What sticks lies elsewhere on the page after each
 * scroll, though nothing in it moved: what counts there is where the part of the page lies that it sticks in.
 */
const linesOf = (list: HTMLElement) =>
  [...list.children].map((line) => {
    let top = 0;
    let at: Element | null = line;
    const height = line instanceof HTMLElement ? line.offsetHeight : 0;
    while (at instanceof HTMLElement) {
      const sticks: boolean = getComputedStyle(at).position === "sticky";
      if (!sticks) top += at.offsetTop;
      at = sticks ? at.parentElement : at.offsetParent;
    }
    return { line, top, height };
  });

/**
 * A list with a button in each line. When a line goes, the next one comes to lie under the pointer, and a second press
 * would do to that one what was meant for the first. So once a line has come, gone, moved or grown, the buttons in the list
 * take only a press that began half a second after that. It says so to a screen reader, and looks the same.
 *
 * When the button that had the focus goes, the line that took its place has it, and not the button in that: a key that is
 * pressed twice does nothing there, and Tab goes on from there.
 */
export const RestingList = (props: Omit<ComponentProps<"ul">, "ref">) => {
  const list = useRef<HTMLUListElement>(null);
  const was = useRef<ReturnType<typeof linesOf>>(undefined);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const focused = useRef<Element>(undefined);
  const takes = useRef(false);
  const [rests, setRests] = useState(false);

  const look = useRef(() => {
    if (list.current === null) return;
    const now = linesOf(list.current);
    const { current: before } = was;
    const isSame =
      now.length === before?.length &&
      now.every(({ line, top, height }, at) => {
        const one = before[at];
        return one?.line === line && one.top === top && one.height === height;
      });
    if (isSame) return;
    was.current = now;
    takes.current = false;
    setRests(false);
    clearTimeout(timer.current);
    timer.current = setTimeout(() => {
      takes.current = true;
      setRests(true);
    }, MOMENT);
    const gone = focused.current;
    if (gone?.isConnected === false && document.activeElement === document.body) {
      focused.current = undefined;
      const at = before?.findIndex(({ line }) => line.contains(gone)) ?? -1;
      const next = now[Math.min(at, now.length - 1)]?.line;
      if (next instanceof HTMLElement) {
        next.tabIndex = -1;
        moveFocus(next, { preventScroll: true });
      }
    }
  }).current;

  useLayoutEffect(look);
  useLayoutEffect(() => {
    // Whatever changes above the list, or in one of its lines, changes the height of one of these.
    const heights = new ResizeObserver(look);
    for (let at: Element | null = list.current; at !== null; at = at.parentElement) {
      heights.observe(at);
    }
    return () => {
      heights.disconnect();
      clearTimeout(timer.current);
      was.current = undefined;
    };
  }, [look]);

  return (
    <Rest value={{ rests, takes }}>
      <ul
        {...props}
        ref={list}
        // Before a button hears of the press: a line can have moved where no height changed.
        onPointerDownCapture={look}
        onKeyDownCapture={look}
        onFocus={({ target }) => {
          focused.current = target;
        }}
      />
    </Rest>
  );
};

/** For a button in the line of such a list. Anywhere else it changes nothing. */
export const useRest = () => {
  const rest = useContext(Rest);
  const presses = usePresses(rest?.takes ?? always);
  return rest === undefined ? { waits: false } : { waits: !rest.rests, presses };
};
