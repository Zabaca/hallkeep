# How Hallkeep looks and reads

Chosen by the lead on 2026-12-23 from three directions drawn on the same screens. The owner has not chosen yet and may change it. The three are on the branches `20-design-a` (the register), `20-design-b` (the hall) and `20-design-c` (say it, see it, answer it), each under `design/` with screenshots.

**The base is C.** Its stylesheet and screens are the reference for type, colour, spacing and layout: `git show origin/20-design-c:design/c/README.md`.

## What it is

- **One colour means "this waits for you".** An agent's question, the passkey button, a fix, a seat left to remove by hand. Answer it and the colour goes. It is used for nothing else, so a screen without it needs nothing. It is a token: an organization can set its own.
- **A list, and the thing beside it.** Choosing something opens it next to what mentioned it. On a phone it opens over it, and back returns to the same place.
- **Sentences for what happened, tables for what there is.** "ops-agent gave Clinic managers access to Notion" is a sentence. Thirty people are a table with columns that line up, from A.
- **One line on every page** finds people, apps, groups and entries, and offers the actions a person may do. It matches words and does not pretend to understand more: what it cannot match, it says.
- **"Copy as"** gives the command and the file for what is on screen.
- **A mark for each kind of thing**, always the same and never alone without its name: person, agent, group, app, file.

## Taken from A, the register

- A plan reads as corrections: the old words struck, the new ones beside them, then who gains and who loses. Taking something from people needs a tick that says so before Apply can be pressed.
- The audit log is ruled lines: when, what, who, entry number. A given yes is written on the request itself, with the name and time.
- Two addresses that differ are lined up part by part, and only the difference is marked.

## How it speaks

- The title of a page says the state: "Three things wait for your yes", not "Dashboard".
- Buttons say what will happen: "Yes, make Tom an admin", not "Confirm".
- What a change does to people comes before what it does to settings.
- Nobody is blamed: "They did nothing wrong" when an app is set up wrongly.
- Advanced is closed, and says how many settings are in it and whether any is not the usual.

## What it must pass

360 px and up, light and dark, keyboard alone, a screen reader, WCAG AA contrast, reduced motion.
