import { expect, test } from "bun:test";
import { forGood } from "./for-good.ts";

const nothing = { ids: 0, saml: false, accounts: 0 };

// The words of the page on which somebody allows it: `lost` in crates/api/src/approvals/words.rs.
test("each kind that goes with an app for good is said, and no other", () => {
  expect(forGood(nothing)).toEqual([]);
  expect(forGood({ ...nothing, ids: 37 })).toEqual([
    "37 people are known there by an id of their own, which nobody can make again.",
  ]);
  expect(forGood({ ids: 1, saml: true, accounts: 3 })).toEqual([
    "1 person is known there by an id of their own, which nobody can make again.",
    "What was set up in it for SAML goes for good: its addresses and its certificates.",
    "What is known of the accounts of 3 people in it goes for good, with each yes that was given to them. Hallkeep closes none of them after that, also not for people who have left.",
  ]);
  expect(forGood({ ...nothing, accounts: 1 })[0]).toStartWith(
    "What is known of the accounts of 1 person in it",
  );
});
