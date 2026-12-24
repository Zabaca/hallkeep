import type { CSSProperties } from "react";
import { type Compared, compareAddresses, legible } from "../lib/address.ts";
import { words } from "./Addresses.words.ts";
import { Breakable } from "./Breakable.tsx";
import "./Addresses.css";

export interface Side {
  /** "Grafana sent", "Its list allows". */
  label: string;
  address: string;
}

const Part = ({ text }: { text: Compared["sent"] }) => {
  const [before = "", differs = "", after = ""] = text.map(legible);
  return (
    <>
      <Breakable text={before} />
      {differs !== "" && (
        <mark>
          <Breakable text={differs} />
        </mark>
      )}
      <Breakable text={after} />
    </>
  );
};

/**
 * Two addresses lined up part by part, with only the difference marked. A part one of them
 * has and the other lacks leaves a hole. The picture is for the eye; a screen reader gets
 * both addresses whole and the difference in words.
 */
export const Addresses = ({ sent, allowed }: { sent: Side; allowed: Side }) => {
  const parts = compareAddresses(sent.address, allowed.address);
  const differing = parts.filter((p) => p.differs);
  const sides = [
    { ...sent, key: "sent" as const },
    { ...allowed, key: "allowed" as const },
  ];
  return (
    <figure className="addresses">
      <div
        className="parts"
        aria-hidden="true"
        style={{ "--parts": parts.length } as CSSProperties}
      >
        {sides.map((side, row) => (
          <span key={side.key} className="parts-side" style={{ "--side": row } as CSSProperties}>
            {side.label}
          </span>
        ))}
        {parts.map((part, column) =>
          [
            <span
              key={`${part.part}-name`}
              className="parts-name"
              style={{ "--part": column } as CSSProperties}
            >
              {words.part[part.part]}
            </span>,
            ...sides.map((side, row) => (
              <span
                key={`${part.part}-${side.key}`}
                className="parts-value"
                style={{ "--part": column, "--side": row } as CSSProperties}
              >
                {part[side.key].join("") === "" ? (
                  <span className="hole">{words.none}</span>
                ) : (
                  <Part text={part[side.key]} />
                )}
              </span>
            )),
          ].flat(),
        )}
      </div>
      <div className="visually-hidden">
        {sides.map((side) => (
          <p key={side.key}>
            {side.label}: {legible(side.address)}
          </p>
        ))}
      </div>
      <figcaption>
        {differing.length === 0
          ? words.same
          : words.differ(differing.map((p) => words.part[p.part]))}
      </figcaption>
    </figure>
  );
};
