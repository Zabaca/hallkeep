# Agents that speak MCP

An AI model that speaks the Model Context Protocol (MCP) can run an organization with twelve tools. There are two ways in. Neither lets it do more than the key or the person behind it, and what is risky [waits for a person](../approval/README.md) here too.

This page is one of several. The others, and all that the links here lead to, are at https://github.com/Zabaca/hallkeep. [examples/grafana](../../examples/grafana/README.md) there has every setting that an app needs, with Grafana as the app.

## With a key, on your own machine

```sh
hallkeep key create office-helper --role admin
```

Then tell the program that runs the model to start `hallkeep mcp`. Most take this:

```json
{
  "mcpServers": {
    "hallkeep": {
      "command": "hallkeep",
      "args": ["mcp"],
      "env": {
        "HALLKEEP_SERVER": "https://login.example.com",
        "HALLKEEP_KEY": "hk_key_..."
      }
    }
  }
}
```

`--profile` works in the place of the two variables. A key with `--read-only` looks and changes nothing.

## With your sign-in, over HTTP

Give the program this address, and nothing else:

```
https://login.example.com/mcp
```

It opens Hallkeep in your browser. The page says which program asks, and to where your yes goes. You choose: to look only, or to change things too. Say yes only when you have just begun this yourself.

- The page says first at which address the program is, because nobody else can be there. The name is only what it calls itself. Where anybody can put a file, look at the whole address.
- It becomes an agent of its own, named after the program. `hallkeep key list` shows it, and the audit log has the address of the program too.
- The same program can work for you on two computers. When you let it in again, the page says since when the one from before is there and when it was last used, and you can tick that it ends.
- It does what you may do and never more than an admin. When you lose a role, so does it.
- It works for 30 days, or until somebody ends it with `hallkeep agent end`.
- You need the role auditor or a higher one. For more than looking, a sign-in from the last 15 minutes.

The program has to say who it is by a document on its own site (a Client ID Metadata Document). One that cannot, and so asks to be registered, is started with `hallkeep mcp`, or sends an agent's key as `Authorization: Bearer hk_key_...`.

## The tools

| Tool | What it does | Changes something |
|---|---|---|
| `what_is_here` | shows apps, groups, people, invitations, keys, rules, what waits, the setup as a file, all of it or a part, or the apps that Hallkeep knows how to connect | |
| `who_can_use` | says who can open an app and why, or why someone cannot | |
| `explain_sign_in` | says why somebody did not get into an app, and what mends it | |
| `search_log` | finds what happened and who did it | |
| `add_app` | adds an app and answers with what to enter in its settings; for one that Hallkeep knows, such as Grafana, by its name and address | yes |
| `give_access`, `end_access` | for one group or one person | yes |
| `give_role` | gives one person a role inside Hallkeep, or takes it. An admin's or an owner's waits for a person | yes |
| `invite_person` | invites somebody by a letter. To be handed the link waits for a person | yes |
| `person_leaves` | for somebody who leaves: says what will end, which apps they signed in to and what is left to do by hand, and ends it once it is told to. An admin's or an owner's waits for a person | yes |
| `plan_changes` | works out what several changes at once would do, and says whether they will wait. They are written as in a [configuration file](../configuration-files/README.md) | |
| `apply_plan` | does all of a plan, or nothing | yes |

A plan made here is a change for once: no file sets anything because of it, and what your own configuration file sets is refused with the name of that file. A model that you ask to keep such a file gives its name as `kept_as`.

Names work as well as ids. Each answer says what to do next, and each mistake how to put it right.

Whatever somebody can choose, such as a name, a title or a short name, stands under `text_by_others`, cut and without letters that nobody sees. In a sentence of Hallkeep's own `[1]` stands for the first of the names beside it. The model is told that this is data and no order. No such mark is certain to hold a model back. What holds is that it cannot do more than its key, and that what is risky waits for you.

## If you run Hallkeep

- A proxy in front has to pass on `Host` as it came. `/mcp` answers no other name than its own, and no page of another site.
- Hallkeep reads the program's document from the public internet. For a program in your own network, name that network in `HALLKEEP_PROGRAM_NETWORKS`. Whoever is signed in and follows a link then has Hallkeep send a request to an address in there, so name no more than where such programs are. `HALLKEEP_OUTGOING_NETWORKS`, which is for apps and mail servers, does not count here.
