# Direction B: the hall

Open `index.html`. Throwaway HTML and CSS, no build, no request to another host.

**The idea.** Hallkeep is a building seen from above. People stand in the hall, each app is a room, and the door in the wall between them says how things are: wide open with light coming through (there is a way in and it works), stuck at an angle (there is a way in and it fails), or shut (nobody has a way in). The console is built the same way: its menu is the hall, and the page you are on is the room whose door stands open.

**The one particular thing.** The door is the status, everywhere, at every size: in the menu, on the wall of ten doors on Home, between "who can go in" and "the app" on Apps, once per app on a person's page, and as Now and After in an agent's plan. It is told by angle as well as colour, and a word always stands beside it. One more rule goes with it: people are round and agents are square, so what an agent did shows before it is read.

**Type.** National Park (letters after routed park signs) for headings and names; Atkinson Hyperlegible Next for text; its Mono for addresses and values, because it keeps look-alike letters apart. All SIL Open Font License, copied into `fonts/` with their licences, about 91 KB together.

**Colour.** Each has one job. Plaster pink is the hall, where people are. Bottle green is walls and ink. Marigold is a way in, so it is also the button that says yes. Tomato is a jam, and the button that ends something is a darker red. Blue is an agent, and the ring that shows keyboard focus. In the dark the plan is reversed: green floors, pink walls, lamps on.

**Where it is weak.**

- A person has to learn once that a door seen from above is a door. The words carry it until then.
- What is not an app has no door: sign-in rules, sessions and the audit log are plain lists, and a rule change in a plan is only words.
- One dot per person reads well to about 40 people. Past that it needs one dot for several, or a number.
- "Way in", "door" and "jammed" sit beside the glossary's "access" and "connection". If this is chosen, the glossary has to say which words the screens use.
- The pink is a strong opinion, and a company's own colour on the sign-in page would have to replace it or live beside it.
- People shows only the three people the ticket names, so the full list of 31 is not drawn.

`shots/` holds every screen as `<screen>-<width>-<theme>.png`.
