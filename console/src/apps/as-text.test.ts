import { describe, expect, test } from "bun:test";
import { type AsText, commandOf, fileOf } from "./as-text.ts";

const wiki: AsText = {
  name: "wiki",
  title: "Robin's $(wiki)",
  launch_address: "https://wiki.example.com/",
  public: false,
  redirect_addresses: ["https://wiki.example.com/back?a=1&b=2"],
  logout_addresses: [],
  pkce_required: true,
  groups_in_id_token: true,
  offline_access: false,
  outlasts_sign_out: false,
  tell_sign_out_address: null,
  host: undefined,
  groups: ["front-desk"],
  people: false,
};

describe("an app as text", () => {
  test("is a command that a shell reads as it stands", () => {
    expect(commandOf(wiki)).toBe(
      [
        "hallkeep app add wiki --title 'Robin'\\''s $(wiki)' \\",
        "  --redirect 'https://wiki.example.com/back?a=1&b=2' \\",
        "  --launch https://wiki.example.com/ \\",
        "  --groups-in-id-token",
        "hallkeep access grant --app wiki --group front-desk",
      ].join("\n"),
    );
  });

  test("is a part of a configuration file", () => {
    expect(fileOf(wiki)).toContain('title = "Robin\'s $(wiki)"');
    expect(fileOf(wiki)).toContain('access = ["front-desk"]');
  });

  test("leaves out a list of access that would not be the whole one", () => {
    const some = fileOf({ ...wiki, people: true });
    expect(some).not.toContain("access = [");
    expect(some).toContain('# "access" is left out');
  });

  test("names the front check", () => {
    const front = { ...wiki, public: true, redirect_addresses: [], host: "wiki.example.com" };
    expect(commandOf(front)).toContain("front-check add wiki --host wiki.example.com");
    expect(fileOf(front)).toContain('[apps.wiki.front_check]\nhost = "wiki.example.com"');
    expect(fileOf(front)).not.toContain("redirect_addresses");
  });
});
