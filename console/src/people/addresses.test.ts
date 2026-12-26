import { describe, expect, test } from "bun:test";
import { addressesIn, asTyped } from "./addresses.ts";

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

  test("a surname before a comma needs no quotes, also in a list of them", () => {
    const all = addressesIn(
      "Duarte, Ana <ana@example.com>, Weber, Jo <jo@example.com>; sam@example.com, Ito, Sam <ito@example.com>",
    );
    expect(all).toEqual([
      { address: "ana@example.com", name: "Duarte, Ana" },
      { address: "jo@example.com", name: "Weber, Jo" },
      { address: "sam@example.com" },
      { address: "ito@example.com", name: "Ito, Sam" },
    ]);
  });

  test("what is parted by a semicolon or has an address of its own is no surname", () => {
    expect(addressesIn("wrong; Ana <ana@example.com>\nrobin, <jo@example.com>")).toEqual([
      { address: "wrong" },
      { address: "ana@example.com", name: "Ana" },
      { address: "robin" },
      { address: "jo@example.com" },
    ]);
  });

  test("rows of a table bring their names, in one cell or in two", () => {
    const rows =
      "Mina Okafor\tmina@example.com\nJonas\tWeber\tjonas@example.com\t\n\tsam@example.com";
    expect(addressesIn(rows)).toEqual([
      { address: "mina@example.com", name: "Mina Okafor" },
      { address: "jonas@example.com", name: "Jonas Weber" },
      { address: "sam@example.com" },
    ]);
  });

  test("two addresses in one row are two", () => {
    expect(addressesIn("a@example.com\tb@example.com")).toHaveLength(2);
  });

  test("what was typed can stand in the field again", () => {
    const typed = addressesIn("Duarte, Ana <ana@example.com>\njo@example.com");
    expect(addressesIn(typed.map(asTyped).join("\n"))).toEqual(typed);
  });

  test("nothing is nothing", () => {
    expect(addressesIn(" \n , ; ")).toEqual([]);
  });

  test("what is no address is left for the server to refuse", () => {
    expect(addressesIn("robin")).toEqual([{ address: "robin" }]);
  });
});
