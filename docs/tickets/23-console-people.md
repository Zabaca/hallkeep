# 23. Console: people, groups, and someone leaving

**Outcome:** a colleague is added in one form, and one who leaves is out in one action whose result can be believed.

**Read:** `docs/design.md`, the people screens of design C, results of 13, 14 and 21.

**Owns:** `console/src/people`, `console/src/groups`.

## Build

- **Add someone:** address, groups, send. The link is always there too, for when mail is not set up. Several addresses at once can be pasted.
- **A person:** what they can open and through what, their groups, their role, how they sign in as far as an organization may know it (not which other organizations they belong to, and not that there are any), what they did lately. Start a recovery: says that it goes to their own address and that nobody here sees it.
- **Leaving:** what will end is listed before the button, and after it the report: what ended, what the app will notice within five minutes, what is left to do by hand and where. Ticket 34 adds provisioning to the same report. Coming back is by invitation.
- **Groups:** members, what they open, where they come from. Removing one says first who loses what.
- Lists stay quick with 5,000 people: search and paging by the server.

## Done when

Browser tests for each path, at 360 px too. Someone made to leave loses an app that is open in another browser at its next refresh. The owner who is the last one cannot leave, and is told what to do.
