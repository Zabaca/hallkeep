# 23. Console: people, groups, and someone leaving

**Outcome:** a colleague is added in one form, and one who leaves is out in one action whose result can be believed.

**Read:** `docs/design.md`, the people screens of design C, `console/README.md`, results of 12, 13, 14 and 21, and ticket 22 with its Result (`22-console-apps`): what its page does with states, folding and words is the example.

**Owns:** `console/src/people`, `console/src/groups`.

## Build

- **Add someone:** address, groups, send. The link is always there too, for when mail is not set up. Several addresses at once can be pasted.
- **A person:** what they can open and through what, their groups, their role, how they sign in as far as an organization may know it (not which other organizations they belong to, and not that there are any), what they did lately. Start a recovery: says that it goes to their own address and that nobody here sees it.
- **Leaving:** what will end is listed before the button, and after it the report: what ended, what the app will notice within five minutes, what is left to do by hand and where. Ticket 34 adds provisioning to the same report. Coming back is by invitation.
- **Groups:** members, what they open, where they come from. Removing one says first who loses what.
- **What this moment needs, and the rest folded** (22): somebody invited who has not come yet, somebody who is here, somebody who left, are three different pages. The invited one leads with the link or the letter and until when it works; the one who is here with what they can open; the one who left with what is still to do by hand.
- **The link by hand** (17): where no mail server is set up, or an agent invited somebody, a button makes a new link for a person to hand on, shows it once (`SecretOnce`) and says that the one before stops working. An agent is never handed it.
- **An address** is said to be theirs or not yet shown to be, and what that means: some apps let nobody in without. Changing it says what happens until the new one is theirs: no letter goes out by itself, and they confirm it on their own page about how they sign in.
- **A recovery** (12): who may start one, that a second person may have to agree, that it is under way and until when, and how to stop it. Nobody starts one for themselves here, and the page says what they do instead.
- **Two with the same name** are told apart wherever a name stands alone: by their address.
- **A mail server** (13): "Add someone" says when letters cannot be sent and leads to the settings (24 makes that page; until then the command).
- Lists stay quick with 5,000 people: search and paging by the server.

## Done when

Browser tests for each path, at 360 px too. Someone made to leave loses an app that is open in another browser at its next refresh. The owner who is the last one cannot leave, and is told what to do.
