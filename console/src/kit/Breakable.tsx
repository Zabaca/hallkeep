import { Fragment } from "react";

/**
 * A long address or value that wraps where a reader would break it, before a slash or a dot,
 * and only then anywhere. It adds no character, so what is selected and copied is unchanged.
 */
export const Breakable = ({ text }: { text: string }) =>
  text.split(/(?=[/.?&=#])|(?<=[@_])/).map((piece, i) => (
    // biome-ignore lint/suspicious/noArrayIndexKey: the pieces of one string, never reordered
    <Fragment key={i}>
      {i > 0 && <wbr />}
      {piece}
    </Fragment>
  ));
