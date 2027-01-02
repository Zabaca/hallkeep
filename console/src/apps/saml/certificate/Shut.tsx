import { useApi } from "../../../api/organization.ts";
import { Confirm } from "../../../kit/Confirm.tsx";
import { theDate } from "../../when.ts";
import { words } from "./Certificate.words.ts";
import type { Done } from "./EachApp.tsx";
import {
  type App,
  activeOf,
  answeredWith,
  endShut,
  isBelow,
  isOver,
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
  const other = login.keys.find(opens);
  const signs = activeOf(login)?.id === first.id;
  // Nobody can go over to the other one when it is past its end, so it goes too, unless an app is answered with it.
  const over = signs && other !== undefined && isOver(other) ? other.certificate : null;
  const isStuck = over !== null && login.apps_staying.length > 0;
  const isLeft = other !== undefined && over === null;
  const goes = isLeft ? 1 : login.keys.length;
  const isNew = newOf(login)?.id === first.id;
  const stop = other !== undefined ? answeredWith(apps, login, first) : apps;
  const titles = stop.map((app) => app.title);
  const label = isLeft ? words.shut.end(isNew) : words.shut.renew(stop.length);
  return (
    <div className="stack-tight">
      <p>
        <b>
          {other !== undefined
            ? words.shut.one(isNew, signs, titles, apps.length)
            : words.shut.none(shut.length)}
        </b>
      </p>
      <p>
        {!isNew && other !== undefined && stop.length === 0 && apps.length > 0
          ? words.shut.firstNew
          : words.shut.first}
      </p>
      {over !== null && <p>{words.shut[isStuck ? "overStays" : "over"](theDate(over.ends_at))}</p>}
      {may && !isStuck && (
        <div className="buttons">
          <Confirm
            trigger={label}
            title={words.shut.title(goes)}
            lost={[words.shut.stops(titles, isLeft), words.shut.gone(goes)]}
            yes={{
              label: words.shut.yes(goes),
              busyLabel: words.ending,
              action: () =>
                done(endShut(api, shut, { all: apps, stop }, over !== null), (now) => {
                  if (!isLeft) return words.outNow(titles, titles, [], isBelow(now));
                  return isBelow(now) ? words.shut.ended(titles) : words.since(words.shut.isEnded);
                }),
            }}
            no={words.shut.keep(goes)}
          />
        </div>
      )}
    </div>
  );
};
