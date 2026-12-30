import { useRead } from "../api/read.ts";
import { words } from "./Key.words.ts";
import "../apps/apps.css";

/** Of each of these apps that lets its own key make customers, that a key which changes it does that unasked. */
export const Unasked = ({ apps }: { apps: readonly string[] }) => (
  <>
    {apps.map((app) => (
      <Of key={app} app={app} />
    ))}
  </>
);

const Of = ({ app }: { app: string }) => {
  const { load } = useRead("/apps/{app}/customer-making", { app });
  if (load.state !== "ready" || !load.value.on) return null;
  return (
    <p className="named" role="status">
      {words.unasked(load.value.app.title)}
    </p>
  );
};
