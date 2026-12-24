import { expect, test } from "bun:test";
import { keptByOthers } from "./kept.ts";

const draft = (caller: string, organization: string) =>
  `hallkeep:draft:${caller}:${organization}:new-group`;

test("drafts of others go, and one's own stay, also where another sign-in is asked for", () => {
  const organizations = [
    { id: "practice", caller_id: "robin" },
    { id: "lab", caller_id: null },
  ];
  const mine = [draft("robin", "practice"), draft("robin-in-lab", "lab"), "hallkeep:organization"];
  const others = [
    draft("ana", "practice"),
    draft("robin", "left"),
    `${draft("ana", "practice")}#once`,
  ];
  expect(keptByOthers([...mine, ...others], organizations)).toEqual(others);
});
