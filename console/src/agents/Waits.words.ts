/*
 * What of an agent's changes waits for a person's yes. As `Event::risk` and `Event::always_waits` in
 * crates/core/src/approvals.rs have it, and docs/approval/README.md says it: a change there that adds
 * to what waits is added here.
 */

type Groups = readonly (readonly [string, readonly string[]])[];

const all: Groups = [
  [
    "Who is in charge",
    [
      "Making somebody an owner or an admin, or inviting somebody as one",
      "Taking that role from somebody, or removing somebody who has it",
      "Making a key that can change things",
      "Being handed the link of an invitation, with which it could join as that person",
    ],
  ],
  [
    "How people get in",
    [
      "Changing the sign-in rules",
      "Turning an outside login on or off, also for one app",
      "Changing or removing an outside login in use, where that could shut people out or let others in",
      "Letting people in to a SAML app with less than it asks for",
      "Changing somebody’s address, or starting a recovery for them",
      "Disconnecting somebody’s account at an outside login",
    ],
  ],
  [
    "People from outside",
    [
      "Opening an app to another organization, or accepting one of theirs",
      "Letting people sign up or join by a domain, or more of them than before",
      "Making a customer of an app, or letting the app’s own key make them",
      "Giving a first app to somebody who joined by themselves",
    ],
  ],
  [
    "Apps that people already have",
    [
      "Sending people who open one to a website that it did not send them to before",
      "Changing who somebody is there, or what a SAML app is told of them",
      "Changes that stop sign-ins until the app is changed too, such as a new secret for an app that more than ten people have",
      "Changing what happens to people’s accounts inside the app",
    ],
  ],
  [
    "What is lost, or reaches many",
    [
      "Taking apps away from more than ten people, counted over a day",
      "Taking an app, or a role in it, from the people of another organization",
      "Removing an app that holds something of people that cannot be made again",
      "Keeping the audit log for a shorter time",
    ],
  ],
  [
    "Also",
    [
      "Setting or taking back the date on which somebody leaves",
      "Changing the server that sends the letters, or a line, picture or link of the sign-in pages",
    ],
  ],
];

const still: Groups = [
  [
    "People from outside",
    [
      "Letting people sign up or join by a domain, or more of them than before",
      "Letting an app’s own key make customers",
    ],
  ],
  [
    "Outside logins",
    [
      "Turning one on or off, also for one app",
      "Changing or removing one in use, where that could shut people out or let others in",
      "Letting people sign in another way again, where only an outside login would do",
      "Disconnecting somebody’s account at one",
    ],
  ],
  [
    "People and their accounts",
    [
      "Setting or taking back the date on which somebody leaves",
      "Saying what happens to people’s accounts inside an app",
      "Giving somebody at an app, or a customer, an id that was somebody else’s",
    ],
  ],
];

export const words = {
  all: { title: "What waits for a yes", groups: all },
  still: { title: "What waits all the same", groups: still },
} as const;
