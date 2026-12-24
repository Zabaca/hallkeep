import { describe, expect, test } from "bun:test";
import { addressParts, compareAddresses, legible, splitAddress } from "./address.ts";

const differing = (a: string, b: string) =>
  compareAddresses(a, b)
    .filter((c) => c.differs)
    .map((c) => c.part);

const base = "https://grafana.example.com/login/generic_oauth";

describe("splitAddress", () => {
  test("the parts put together are the address, character for character", () => {
    const addresses = [
      base,
      "HTTPS://Grafana.Example.com:443/a%2Fb/?q=1&r=#x",
      "https://user:pass@host.example.com:8080/p",
      "http://[::1]:3000/cb",
      "https://grafana.example.com@other.example.com/",
      "https:\\\\grafana.example.com\\cb",
      "com.example.app:/callback",
      "//host.example.com/x",
      "not an address at all",
      "",
      " https://a.example.com/ ",
      "https://a.example.com/x\ny",
    ];
    for (const address of addresses) {
      const split = splitAddress(address);
      expect(addressParts.map((p) => split[p]).join(""), JSON.stringify(address)).toBe(address);
    }
  });

  test("a name before @ is never read as the host", () => {
    const split = splitAddress("https://grafana.example.com@other.example.com/cb");
    expect(split.user).toBe("grafana.example.com@");
    expect(split.host).toBe("other.example.com");
  });
});

describe("compareAddresses", () => {
  test("marks only the part that differs", () => {
    expect(differing(base.replace(".com", ".com:3000"), base)).toEqual(["port"]);
    expect(differing(base.replace("https", "http"), base)).toEqual(["scheme"]);
    expect(differing(`${base}/`, base)).toEqual(["path"]);
    expect(differing(`${base}?next=x`, base)).toEqual(["query"]);
    expect(differing(base, base)).toEqual([]);
  });

  test("hides no difference that a URL library would smooth over", () => {
    expect(differing(base.replace("grafana", "Grafana"), base)).toEqual(["host"]);
    expect(differing(base.replace(".com", ".com:443"), base)).toEqual(["port"]);
    expect(differing(base.replace("_", "%5F"), base)).toEqual(["path"]);
  });

  test("inside a path, marks only the characters that differ", () => {
    const path = compareAddresses(`${base}/`, base).find((c) => c.part === "path");
    expect(path?.sent).toEqual(["/login/generic_oauth", "/", ""]);
    expect(path?.allowed).toEqual(["/login/generic_oauth", "", ""]);
  });

  test("leaves out a part neither address has", () => {
    expect(compareAddresses(base, base).map((c) => c.part)).toEqual(["scheme", "host", "path"]);
  });
});

describe("legible", () => {
  test("a character that cannot be seen, or can pass for another, is spelled out", () => {
    expect(legible("/cb ")).toBe("/cb<U+0020>");
    expect(legible("a\u200Bb\u202Ec\n")).toBe("a<U+200B>b<U+202E>c<U+000A>");
    expect(legible("gr\u0430fana")).toBe("gr<U+0430>fana");
    expect(legible(base)).toBe(base);
  });

  test("a difference is never cut through the middle of one character", () => {
    const path = compareAddresses("x://h/\u{1F600}", "x://h/\u{1F601}").find(
      (c) => c.part === "path",
    );
    expect(path?.sent).toEqual(["/", "\u{1F600}", ""]);
  });
});
