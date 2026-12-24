# 20. Three design directions, one chosen

**Outcome:** three looks for Hallkeep that a person could tell apart across a room, each shown on the same screens with the same content. The lead picks one; the owner sees all three.

**Read:** ADRs 0006, 0008; `docs/research/console-and-pages.md`.

**Owns:** `design/<direction>/` only. Throwaway: plain HTML and CSS, one shared stylesheet per direction, a little script where a thing must open or move, no build, no request to another host (fonts, if any, are open source and copied in with their licence, 200 KB in all). Each has an `index.html` that links its screens.

## What every direction must do

- Simple first: a person who has never run a login server knows what to do on each screen. "Advanced" is there and closed.
- The app is the only object: its connection and its access are parts of its page.
- Agents do most of the work, and a person mostly looks, checks and approves. The console makes it easy to see what an agent did, and to say yes or no.
- Works at 360 px and at 1440 px, light and dark, by keyboard, with contrast of WCAG AA. System or bundled type.
- No stock look: no purple gradients, no grid of identical cards with icons, no numbers for show. Someone should be able to say what is particular about it.

## Screens, with this content

1. **Sign in** (company "Northwind Dental", on the way to Grafana): passkey first, "another way" second. And the same page as "You do not have access to Payroll", signed in as Mara Lindqvist.
2. **My apps**, what a member sees: 7 apps.
3. **Home of the console**, for an admin: what needs a yes (an agent, "ops-agent", asks to make Tom Okafor an admin; another, "it-helper", asks to add an outside login), what changed lately and who or what did it, and sign-ins that failed today with their cause (Grafana: address mismatch; 3 people).
4. **Apps**, and **one app** (Grafana): is it working, who can use it (2 groups, 1 person, 23 people in all), its connection (values to copy), a test sign-in, "managed by grafana.toml", and Advanced closed and open.
5. **Add an app**: choose Grafana from the templates, type its address, choose who; then the values to copy and "Test sign-in". Also what appears when the test finds the address wrong: sent and allowed side by side, the difference marked, and the fix as a button.
6. **People**, one person (Priya Raman), and **offboarding** her: the confirmation that says what will end, then the report: ended (membership, 2 sessions, 5 apps), told (Slack account deactivated), left by hand (Figma: remove the seat; Notion: plan has no provisioning).
7. **Plan**: an agent's proposed change to 4 things, readable by someone who has never seen a diff, with apply and refuse.

## Done when

All screens exist in both widths and both themes, with screenshots of each in `design/<direction>/shots/`, looked at by the designer and fixed where they are poor, and a `README.md` of half a page: the idea, the type, the colours, the one thing that is particular to it, and where it is weak.
