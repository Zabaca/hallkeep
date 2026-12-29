import { useApi, useOrganization } from "../api/organization.ts";
import { readAgain, useRead } from "../api/read.ts";
import { ActionButton } from "../kit/Button.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import { words } from "./Making.words.ts";

/** Whether the app's own key makes customers of it without asking anybody. */
export const useMaking = (app: string) => {
  const read = useRead("/apps/{app}/customer-making", { app });
  return { read, app, on: read.load.state === "ready" && read.load.value.on };
};

export const Making = ({ of, title }: { of: ReturnType<typeof useMaking>; title: string }) => {
  const { read, app } = of;
  const api = useApi();
  const may = useOrganization().may("manage_apps");
  const say = async (made: ReturnType<typeof api.remove<"/apps/{app}/customer-making">>) => {
    read.put(await made);
    readAgain();
  };
  return (
    <div className="stack-tight named">
      <h3>{words.heading}</h3>
      <Loaded of={read.load} what={words.what}>
        {(is) =>
          is.on ? (
            <>
              <p>{words.on(title)}</p>
              {may && (
                <ActionButton
                  label={words.stop}
                  busyLabel={words.stopping}
                  action={() => say(api.remove("/apps/{app}/customer-making", { app }))}
                />
              )}
            </>
          ) : (
            <>
              <p>{words.off(title)}</p>
              {may && (
                <>
                  <p className="soft">{words.would(title)}</p>
                  <ActionButton
                    label={words.let}
                    busyLabel={words.letting}
                    action={() => say(api.post("/apps/{app}/customer-making", { app }, undefined))}
                  />
                </>
              )}
            </>
          )
        }
      </Loaded>
    </div>
  );
};
