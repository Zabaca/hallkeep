import { describe, expect, test } from "bun:test";
import { addedAtSamePlace, hostOf, launchOf, placeOf, withScheme } from "./address.ts";

describe("what somebody types for an address", () => {
  test("is https unless it says otherwise, and http on this machine", () => {
    expect(withScheme(" grafana.example.com ")).toBe("https://grafana.example.com");
    expect(withScheme("localhost:3000")).toBe("http://localhost:3000");
    expect(withScheme("127.0.0.1:3000/x")).toBe("http://127.0.0.1:3000/x");
    expect(withScheme("http://wiki.example.com")).toBe("http://wiki.example.com");
    expect(withScheme("")).toBe("");
  });

  test("leads the list of apps to the app, and not to where it comes back to", () => {
    expect(launchOf("https://example.com/grafana/")).toBe("https://example.com/grafana/");
    expect(launchOf("https://grafana.example.com/login/generic_oauth")).toBe(
      "https://grafana.example.com/",
    );
    expect(launchOf("not an address")).toBe("not an address");
  });

  test("is a host for a front check, with a port that is not the usual one", () => {
    expect(hostOf("https://wiki.example.com/start")).toBe("wiki.example.com");
    expect(hostOf("wiki.example.com:8443")).toBe("wiki.example.com:8443");
  });
});

describe("an address is added with one press only", () => {
  const has = ["https://grafana.example.com"];

  test("at a place that the app has already", () => {
    const path = "https://grafana.example.com/login/generic_oauth";
    expect(addedAtSamePlace(has, [...has, path])).toEqual([path]);
  });

  test.each([
    "https://evil.example.net/login",
    "http://grafana.example.com/login",
    "https://grafana.example.com:3000/login",
    "https://grafana.example.com.evil.example.net/",
    "https://grafana.example.com@evil.example.net/",
    "nonsense",
  ])("and never %s", (other) => {
    expect(addedAtSamePlace(has, [...has, other])).toBeUndefined();
    // Nor beside one that would do.
    const fine = "https://grafana.example.com/back";
    expect(addedAtSamePlace(has, [...has, fine, other])).toBeUndefined();
  });

  test("and nothing when there is nothing to add", () => {
    expect(addedAtSamePlace(has, has)).toBeUndefined();
    expect(addedAtSamePlace([], ["https://grafana.example.com"])).toBeUndefined();
    expect(placeOf("mailto:robin@example.com")).toBeUndefined();
  });
});
