/*
 * What of an agent's changes waits for a person's yes. As `Event::risk` and `Event::always_waits` in
 * crates/core/src/approvals.rs have it: a change there to what waits is made here too. A line says no
 * more than is so; what is rare may be left out, which the closing sentence says.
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
      "Turning an outside login on or off",
      "Changing or removing an outside login in use, where that could shut people out or let others in",
      "Letting people in to a SAML app with less than it asks for, once somebody was given it",
      "Changing somebody’s address, or starting a recovery for them",
      "Disconnecting somebody’s account at an outside login",
    ],
  ],
  [
    "People from outside",
    [
      "Opening an app to another organization, or accepting one of theirs",
      "Letting people sign up or join by a domain, or more of them than before",
      "Making a customer of an app, unless the app’s own key does it and may do so unasked",
      "Letting an app’s own key make customers unasked",
      "Giving a first app to somebody who joined by themselves",
    ],
  ],
  [
    "Apps that people already have",
    [
      "Sending people who open one to a website that it did not send them to before",
      "Changing who somebody is there, or setting a SAML app to be told more, or other things, of people",
      "For an app that more than ten people have, or that another organization uses: another secret or proxy key, ending its front check, new addresses in place of all the old ones, or another SAML ID or way of signing",
      "Signing with another SAML key for an app that anybody was given",
    ],
  ],
  [
    "Accounts inside apps",
    [
      "Saying yes to what would be done with an app’s accounts, saying whose one of them is, or that nobody else uses the workspace there",
      "Having an app’s accounts deleted or put right unasked, connecting it at another address, or ending a connection that knows of accounts",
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
      "Changing or removing the organization’s own mail server",
      "Putting a line, picture or link on the sign-in pages, or another in its place",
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
      "Turning one on or off",
      "Changing or removing one in use, where that could shut people out or let others in",
      "Letting people sign in another way again, where only an outside login would do",
      "Disconnecting somebody’s account at one",
    ],
  ],
  [
    "People and their accounts",
    [
      "Setting or taking back the date on which somebody leaves",
      "Saying yes to what would be done with an app’s accounts, saying whose one of them is, or that nobody else uses the workspace there",
      "Giving somebody at an app, or a customer, an id that was somebody else’s",
    ],
  ],
];

export const words = {
  all: { title: "What waits for a yes", groups: all },
  still: { title: "What waits all the same", groups: still },
  more: "This list is not complete: a few rarer changes wait too.",
} as const;
