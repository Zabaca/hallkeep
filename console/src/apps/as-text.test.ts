import { describe, expect, test } from "bun:test";
import { type AsText, commandOf, fileOf } from "./as-text.ts";

const wiki: AsText = {
  name: "wiki",
  title: "Büro $(wiki)",
  enabled: true,
  launch_address: "https://wiki.example.com/",
  public: false,
  redirect_addresses: ["https://wiki.example.com/back?a=1&b=2"],
  logout_addresses: [],
  pkce_required: true,
  groups_in_id_token: true,
  profile_in_id_token: true,
  offline_access: false,
  outlasts_sign_out: false,
  tell_sign_out_address: null,
  needs_full_name: false,
  front: undefined,
  roles: [{ name: "editor", title: "Editor" }],
  access: [
    { to: { group: "front-desk" }, role: "editor" },
    { to: { person: "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e" }, role: null },
  ],
};

describe("an app as text", () => {
  test("is commands that a shell reads as they stand", () => {
    expect(commandOf(wiki)).toBe(
      [
        "hallkeep app add wiki --title 'Büro $(wiki)' \\",
        "  --redirect 'https://wiki.example.com/back?a=1&b=2' \\",
        "  --launch https://wiki.example.com/ \\",
        "  --groups-in-id-token \\",
        "  --profile-in-id-token",
        "hallkeep app-role add wiki editor --title Editor",
        "hallkeep access grant --app wiki --group front-desk --role editor",
        "hallkeep access grant --app wiki --person 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
      ].join("\n"),
    );
  });

  test("is no command with what is not the same to every shell, and the file has it", () => {
    for (const mark of ["'", '"', "\\", "!", "\u2018", "\u2019", "\u201a", "\u201b", "\n"]) {
      const app = { ...wiki, title: `Robin${mark}s` };
      expect(commandOf(app)).toBeUndefined();
      expect(
        commandOf({ ...wiki, redirect_addresses: [`https://a.example/${mark}`] }),
      ).toBeUndefined();
      expect(fileOf(app)).toContain(`title = ${JSON.stringify(app.title)}`);
    }
  });

  test("is a part of a configuration file, with each role and whom it goes to", () => {
    const file = fileOf(wiki);
    expect(file).toContain('title = "Büro $(wiki)"');
    expect(file).toContain(
      'access = [{ to = "front-desk", role = "editor" }, "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e"]',
    );
    expect(file).toContain("groups_in_id_token = true\nprofile_in_id_token = true");
    expect(file).toContain('[apps.wiki.roles]\neditor = "Editor"');
  });

  test("says that an app needs a first and a last name", () => {
    const app = { ...wiki, needs_full_name: true };
    expect(commandOf(app)).toContain("--needs-full-name");
    expect(fileOf(app)).toContain("needs_full_name = true");
  });

  test("leaves out a list that would not be the whole one", () => {
    const some = fileOf({ ...wiki, access: undefined, roles: undefined });
    expect(some).not.toContain("access");
    expect(some).not.toContain("roles");
  });

  test("has all of a front check, and that an app is off", () => {
    const front = {
      host: "wiki.example.com",
      proxy_networks: ["192.0.2.0/24"],
      refuse_sent_headers: false,
    };
    const app = { ...wiki, enabled: false, public: true, redirect_addresses: [], front };
    expect(commandOf(app)).toContain("--network 192.0.2.0/24 \\\n  --allow-sent-headers");
    expect(commandOf(app)).toContain("app change wiki --enabled false");
    expect(fileOf(app)).toContain("enabled = false");
    expect(fileOf(app)).toContain(
      '[apps.wiki.front_check]\nhost = "wiki.example.com"\nproxy_networks = ["192.0.2.0/24"]\nrefuse_sent_headers = false',
    );
    expect(fileOf(app)).not.toContain("redirect_addresses");
  });
});
