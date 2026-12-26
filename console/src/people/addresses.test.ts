import { describe, expect, test } from "bun:test";
import { addressesIn } from "./addresses.ts";

describe("addresses that are pasted", () => {
  test("one is one", () => {
    expect(addressesIn("  robin@example.com ")).toEqual([{ address: "robin@example.com" }]);
  });

  test("lines, commas, semicolons and spaces all part them", () => {
    const all = addressesIn(
      "a@example.com, b@example.com;c@example.com\nd@example.com e@example.com",
    );
    expect(all.map((one) => one.address[0])).toEqual(["a", "b", "c", "d", "e"]);
  });

  test("names that a mail program adds come along", () => {
    expect(addressesIn('"Vega, Robin" <robin@example.com>, Sam Ito <sam@example.com>')).toEqual([
      { address: "robin@example.com", name: "Vega, Robin" },
      { address: "sam@example.com", name: "Sam Ito" },
    ]);
  });

  test("one that is there twice counts once", () => {
    expect(addressesIn("Robin@example.com\nrobin@EXAMPLE.com")).toHaveLength(1);
  });

  test("nothing is nothing", () => {
    expect(addressesIn(" \n , ; ")).toEqual([]);
  });

  test("what is no address is left for the server to refuse", () => {
    expect(addressesIn("robin")).toEqual([{ address: "robin" }]);
  });
});
