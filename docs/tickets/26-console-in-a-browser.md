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

So far. The fifth journey, an agent's question, waits for 17 and 24b, and the two fresh looks are still to come.

**Built**

- *Four journeys* in `tests/browser/journeys`, in Chromium, Firefox and WebKit, at 360 and 1440 px, light and dark, and in Chromium by keyboard alone. They run in their own CI job, `journeys`.
- *What is said* at each step of the keyboard walks is written to `tests/browser/said`, which CI keeps as `what-is-said`. VoiceOver was not driven: what is in the files is the accessibility tree and what the live regions were given.
- *What goes wrong on the way* is in `tests/browser/rough.spec.ts`: a change whose answer is lost, two presses on a slow line, two admins, a page that cannot be read again, back after signing out.
- *A filled Hallkeep to walk through by hand:* `DEMO=1 scripts/test-browser demo.spec.ts --reporter=line`.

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
