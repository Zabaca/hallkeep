import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { type Read, readAgain } from "../api/read.ts";
import { ActionButton } from "../kit/Button.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import { words } from "./Making.words.ts";

type Is = Answer<"get", "/apps/{app}/customer-making">;

/** Whether the app's own key makes customers of it without asking anybody. */
export const Making = ({ read, app, title }: { read: Read<Is>; app: string; title: string }) => {
  const api = useApi();
  const may = useOrganization().may("manage_apps");
  const say = async (made: ReturnType<typeof api.remove<"/apps/{app}/customer-making">>) => {
    read.put(await made);
    readAgain();
  };
  return (
    <>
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
    </>
  );
};
