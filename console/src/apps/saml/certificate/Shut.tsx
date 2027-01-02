import { useApi } from "../../../api/organization.ts";
import { Confirm } from "../../../kit/Confirm.tsx";
import { words } from "./Certificate.words.ts";
import type { Done } from "./EachApp.tsx";
import {
  type App,
  activeOf,
  answeredWith,
  endShut,
  isBelow,
  type Login,
  newOf,
  opens,
} from "./keys.ts";

/**
 * What does not open, whom that keeps out, and the way to be rid of it for whoever may. It is the last way: one that is
 * ended stays so when the key ring is found, and then every app needs another certificate for nothing.
 */
export const Shut = ({
  login,
  apps,
  may,
  done,
}: {
  login: Login;
  apps: readonly App[];
  may: boolean;
  done: Done;
}) => {
  const api = useApi();
  const shut = login.keys.filter((key) => !opens(key));
  const [first] = shut;
  if (first === undefined) return null;
  const isLeft = shut.length < login.keys.length;
  const isNew = newOf(login)?.id === first.id;
  const stop = isLeft ? answeredWith(apps, login, first) : apps;
  const titles = stop.map((app) => app.title);
  const label = isLeft ? words.shut.end(isNew) : words.shut.renew(stop.length);
  return (
    <div className="stack-tight">
      <p>
        <b>
          {isLeft
            ? words.shut.one(isNew, activeOf(login)?.id === first.id, titles)
            : words.shut.none(shut.length)}
        </b>
      </p>
      <p>{words.shut.first}</p>
      {may && (
        <div className="buttons">
          <Confirm
            trigger={label}
            title={words.shut.title(shut.length)}
            lost={[words.shut.stops(titles, isLeft), words.shut.gone(shut.length)]}
            yes={{
              label: words.shut.yes(shut.length),
              busyLabel: words.ending,
              action: () =>
                done(endShut(api, shut, { all: apps, stop }), (now) => {
                  if (!isLeft) return words.outNow(titles, titles, [], isBelow(now));
                  return isBelow(now) ? words.shut.ended(titles) : words.since(words.shut.isEnded);
                }),
            }}
            no={words.shut.keep(shut.length)}
          />
        </div>
      )}
    </div>
  );
};
