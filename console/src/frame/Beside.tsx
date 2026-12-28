import { type ReactNode, useEffect, useLayoutEffect, useRef } from "react";
import { Icon } from "../kit/Icon.tsx";
import { moveFocus } from "../lib/focus.ts";
import { words } from "./Beside.words.ts";
import "./Beside.css";

/** A page in two leaves where neither is opened from the other, as on Home. */
export const Leaves = ({ left, right }: { left: ReactNode; right: ReactNode }) => (
  <div className="leaves wide-left">
    <div className="leaf">
      <div className="leaf-inner">{left}</div>
    </div>
    <div className="leaf leaf-thing">
      <div className="leaf-inner">{right}</div>
    </div>
  </div>
);

/**
 * A list, and the thing beside it on a wide screen or over it on a narrow one. Closing,
 * whether by the way back, Escape or the browser's back, returns to the row it came from,
 * with the focus on it and the page scrolled where it was.
 *
 * Rows are found by `data-thing`, which `RuledList`, `DataTable` and `Name` set.
 */
export const Beside = ({
  list,
  other,
  open,
  label,
  back,
  onClose,
  children,
}: {
  list: ReactNode;
  /** What stands beside the list while nothing is open, as on Home. */
  other?: ReactNode;
  /** The id of the open thing, or nothing when the list is alone. */
  open: string | undefined;
  /** The open thing's name. */
  label: string;
  /** What the way back says: the list, or the sentence that led here. */
  back: string;
  onClose: () => void;
  children: ReactNode;
}) => {
  const leaves = useRef<HTMLDivElement>(null);
  const leaf = useRef<HTMLDivElement>(null);
  const thing = useRef<HTMLElement>(null);
  const before = useRef(open);
  const scrolled = useRef(0);

  // Read while the list is still shown: once the thing covers it, its height is gone.
  if (before.current === undefined && open !== undefined) scrolled.current = window.scrollY;

  useLayoutEffect(() => {
    const was = before.current;
    before.current = open;
    if (was === open) return;
    if (open !== undefined) {
      // Wide, it scrolls by itself: each thing is read from its top.
      thing.current?.scrollTo(0, 0);
      moveFocus(thing.current, { preventScroll: true });
      // Narrow, the thing is over the list, so it starts at its own top.
      if (leaf.current?.offsetParent === null) window.scrollTo(0, 0);
    } else if (was !== undefined) {
      window.scrollTo(0, scrolled.current);
      const row = leaves.current?.querySelector<HTMLElement>(`[data-thing="${CSS.escape(was)}"]`);
      // A row that is gone, as after removing its thing, leaves the page to hold the focus.
      moveFocus(row ?? leaf.current?.closest<HTMLElement>("main"), { preventScroll: true });
    }
  }, [open]);

  useEffect(() => {
    if (open === undefined) return;
    const listen = (event: KeyboardEvent) => {
      // An open menu or dialog, or a field being typed in, has its own use for Escape.
      if (event.key !== "Escape" || event.repeat || event.defaultPrevented) return;
      const at = event.target as HTMLElement;
      if (at.closest("input, textarea, select, [role=dialog], [role=alertdialog], [role=menu]")) {
        return;
      }
      event.preventDefault();
      onClose();
    };
    document.addEventListener("keydown", listen);
    return () => document.removeEventListener("keydown", listen);
  }, [open, onClose]);

  const two = open === undefined && other !== undefined;
  const shape =
    open !== undefined
      ? other === undefined
        ? "leaves"
        : "leaves even"
      : two
        ? "leaves wide-left"
        : "leaves alone";

  return (
    <div className={shape} ref={leaves}>
      <div className={two ? "leaf" : "leaf leaf-list"} ref={leaf}>
        <div className="leaf-inner">{list}</div>
      </div>
      {two && (
        <div className="leaf leaf-thing">
          <div className="leaf-inner">{other}</div>
        </div>
      )}
      {open !== undefined && (
        <section ref={thing} className="leaf leaf-thing" aria-label={label} tabIndex={-1}>
          <div className="leaf-inner">
            <button type="button" className="way-back" onClick={onClose}>
              <Icon name="back" />
              <span>{words.back(back)}</span>
            </button>
            {children}
          </div>
        </section>
      )}
    </div>
  );
};
