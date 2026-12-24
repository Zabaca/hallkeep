import { useState } from "react";
import { FindLine } from "../frame/FindLine.tsx";
import { useOpen } from "../frame/use-open.ts";
import { navigate } from "../lib/address-bar.ts";
import { useFind } from "./use-find.ts";

/**
 * The line at the top. What is found opens beside the page that is there, or beside Home when that
 * page is none.
 */
export const Find = ({ beside, home }: { beside: boolean; home: string }) => {
  const [query, setQuery] = useState("");
  const results = useFind(query);
  const { show } = useOpen();
  return (
    <FindLine
      query={query}
      onQuery={setQuery}
      results={results}
      onChoose={({ kind, id }) => {
        if (kind === "job") navigate(id);
        else if (beside) show(id);
        else navigate(`${home}?open=${encodeURIComponent(id)}`);
      }}
    />
  );
};
