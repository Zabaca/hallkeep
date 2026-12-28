import { expect, test } from "bun:test";
import { forGood, kindsOf } from "./for-good.ts";

const nothing = { ids: 0, saml: false, accounts: 0, accounts_known: false };

// The words of the page on which somebody allows it: `lost` in crates/api/src/approvals/words.rs.
test("each kind that goes with an app for good is said, and no other", () => {
  expect(forGood(nothing)).toEqual([]);
  expect(forGood({ ...nothing, ids: 37 })).toEqual([
    "37 people are known there by an id of their own, which nobody can make again. Added again, the app may take them for somebody new.",
  ]);
  expect(forGood({ ids: 1, saml: true, accounts: 3, accounts_known: true })).toEqual([
    "1 person is known there by an id of their own, which nobody can make again. Added again, the app may take them for somebody new.",
    "What was set up in it for SAML goes for good: its addresses and its certificates.",
    "What is known of the accounts that 3 people have or may have in it goes for good, with any yes that was given to one of them. Hallkeep closes none of them after that, also not for people who have left.",
  ]);
  expect(forGood({ ...nothing, accounts: 1 })).toEqual([
    "What is known of the accounts that 1 person has or may have in it goes for good. Hallkeep closes none of them after that, also not for people who have left.",
  ]);
});

test("the API hears each kind that was said, and an empty text where nothing goes", () => {
  expect(kindsOf(nothing)).toBe("");
  expect(kindsOf({ ...nothing, ids: 37 })).toBe("ids");
  expect(kindsOf({ ids: 1, saml: true, accounts: 3, accounts_known: true })).toBe(
    "ids,saml,accounts,accounts_known",
  );
});
