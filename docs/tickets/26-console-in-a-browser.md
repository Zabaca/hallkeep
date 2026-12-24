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
