# 26. The whole console in real browsers

**Outcome:** what a person meets has been walked through by something other than the ones who built it.

**Owns:** `tests/browser`, and fixes anywhere in `console` and the templates.

## Build

- Whole journeys, not screens: the first hour of a new owner; adding a colleague, who signs in on a phone; an app that does not work, found and fixed; a colleague leaving; an agent's question. In Chromium, Firefox and WebKit, at 360 and 1440 px, light and dark.
- By keyboard alone, and with a screen reader's own output (VoiceOver driven on a Mac if it can be, the accessibility tree otherwise): what is said at each step is kept in a file and read by someone.
- Slow network, a failed request in each step, two tabs, going back, a reload in the middle.
- **A fresh look:** an agent that has seen neither the design nor the code gets the five journeys as goals and a browser, and says where it hesitated. Fix what it found; do it once more with another.
- Numbers: first load, time to a usable Home on a slow phone, a list of 5,000.

## Done when

The five journeys pass in three browsers in CI, and the second fresh look finishes them all without help.

## Result

So far. All five journeys are built. Both fresh looks are done, and both were before the pages of agents, so no fresh look has had the agent's question.

**Built**

- *Five journeys* in `tests/browser/journeys`, in Chromium, Firefox and WebKit, at 360 and 1440 px, light and dark, and in Chromium by keyboard alone. They run in their own CI job, `journeys`. In the fifth, an agent is added in the console, asks for something risky with the program, and waits; a person reads the question, signs in again, says yes, and the line in the log names both, which it did not before.
- *What is said* at each step of the keyboard walks is written to `tests/browser/said`, which CI keeps as `what-is-said`. VoiceOver was not driven: what is in the files is the accessibility tree and what the live regions were given.
- *What goes wrong on the way* is in `tests/browser/rough.spec.ts`: a change whose answer is lost, two presses on a slow line, two admins, a page that cannot be read again, back after signing out.
- *A filled Hallkeep to walk through by hand:* `DEMO=1 scripts/test-browser demo.spec.ts --reporter=line`.

**The first fresh look** reached five of its six goals with 0 to 2 wrong turns, and connecting an app half. PR 84 mended 12 of its 13 points, each with a test or a journey:

- *Stopped somebody, or was not so:* connecting an app never asked for the callback address; a tab went on waiting after a try that was refused, when whoever watched had no access to the app; "I am not sure" answered with a code, and "Yes" was chosen beforehand; a yes did not say that a second step is still asked for; a check for somebody else read as if the app were connected; after someone left, nothing said that their own sign-in to Hallkeep stays; in the log, words that match nothing stood over the whole log, and two words found nothing; what a link made by hand does was not said at its button.
- *Smaller:* an owner with one passkey was not told; "no person is called that" of somebody who had access already; sentences about one's own access, the letter about who asks and "Open it where you always do"; after an address was allowed the table showed the old one alone.
- *Not mended there:* the invitation does not say which apps a group opens (it went to 26b).

**The second fresh look**, by somebody new without the first one's notes, reached all six goals with 1, 1, 1, 0, 0 and 2 wrong turns. What it found and who mends it is [26b](26b-second-fresh-look.md).

**Measured** by `tests/browser/numbers.spec.ts`: Chromium at 360 px with a processor four times slower, 150 ms each way, 1.6 Mbit/s down (a mid-range phone as Lighthouse takes one). The program is a debug build on the same machine, and TLS is not in it.

| What | Takes |
|---|---|
| The sign-in page, nothing kept | 0.9 s |
| Home, nothing kept: 178 KB with typefaces, painted after 1.2 s | 2.0 s |
| Home, again | 1.1 s |
| The list of People, with 5,000 | 1.1 s |
| 50 more of them; one of them found by name; one found from the line at the top | 0.9 to 1.0 s |
| A group of 5,000; an app that is open to them | 2.1 s |

The group and the app's page read 200 names at once, about 66 KB, since answers of the API are not compressed.
