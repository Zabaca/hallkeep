import { useApi } from "../../../api/organization.ts";
import { Confirm } from "../../../kit/Confirm.tsx";
import { words } from "./Certificate.words.ts";
import type { Done } from "./EachApp.tsx";
import { endShut, isBelow, type State, stillThere } from "./keys.ts";
import { shutSays } from "./says.ts";

/**
 * What does not open, whom that keeps out, and the way to be rid of it for whoever may. It is the last way: one that is
 * ended stays so when the key ring is found, and then every app needs another certificate for nothing.
 */
export const Shut = ({ of, may, done }: { of: State; may: boolean; done: Done }) => {
  const api = useApi();
  const { shut, left, next, stop, rest, all, leftIsOver, isStuck } = of;
  if (shut.length === 0) return null;
  const [what, ...more] = shutSays(of);
  // The other one goes too when no app can go over to it.
  const isLeft = left !== undefined && !leftIsOver;
  const goes = isLeft ? 1 : of.login.keys.length;
  const titles = stop.map((app) => app.title);
  const label = isLeft ? words.shut.end(next?.id === shut[0]?.id) : words.shut.renew(stop.length);
  return (
    <div className="stack-tight">
      <p>
        <b>{what}</b>
      </p>
      {more.map((one) => (
        <p key={one}>{one}</p>
      ))}
      {may && !isStuck && (
        <div className="buttons">
          <Confirm
            trigger={label}
            title={words.shut.title(goes)}
            lost={[words.shut.stops(titles, isLeft, rest.length), words.shut.gone(goes)]}
            yes={{
              label: words.shut.yes(goes),
              busyLabel: words.ending,
              action: () =>
                done(endShut(api, shut, { all, stop }, leftIsOver), (now) => {
                  const there = stillThere(now, stop);
                  if (!isLeft) return words.outNow(titles, there, [], isBelow(now));
                  return isBelow(now) ? words.shut.ended(there) : words.since(words.shut.isEnded);
                }),
            }}
            no={words.shut.keep(goes)}
          />
        </div>
      )}
    </div>
  );
};
