/** What an organization, or one of its apps, shows of itself on the sign-in pages. */
export const words = {
  title: "Look of the sign-in pages",
  kind: "Settings",
  ofApp: "How its sign-in looks",
  changeLook: "Change how its sign-in looks",
  backTo: (app: string) => `Back to ${app}`,
  organizations: "As the organization's",
  form: "The look",
  nothing: "As Hallkeep draws it",
  with: (parts: readonly string[]) =>
    `With ${parts.length < 2 ? parts.join("") : `${parts.slice(0, -1).join(", ")} and ${parts.at(-1)}`}`,
  parts: {
    picture: "a picture",
    colour: "a colour",
    line: "a line of text",
    links: "links",
  },
  picture: "Picture",
  pictureDark: "Picture for dark screens",
  pictureHelp:
    "A still PNG, JPEG or WebP picture of at most 512 KB and 1024 pixels a side; of a photo, one of some 300 by 400. Its colour profile is dropped, so a picture in a wide range of colours may look a little duller. It is used as soon as you choose it.",
  pictureDarkHelp:
    "For where the screen is dark. Without one, the other picture is shown there too.",
  none: "No picture.",
  theirs: "No picture of its own. The organization's is shown.",
  asNow: "As it is now",
  choose: "Choose a picture",
  chooseDark: "Choose a picture for dark screens",
  sending: "Sending the picture…",
  takeAway: "Take the picture away",
  takeAwayDark: "Take the picture for dark screens away",
  taking: "Taking it away…",
  tooLarge: {
    code: "picture_refused",
    title: "This picture is larger than 512 KB. Nothing was changed.",
    detail: "",
    fix: "Choose a smaller one; of a photo, one of some 300 by 400.",
  },
  labels: {
    colour: "Colour",
    line: "Line of text",
    help_address: "Address for help",
    terms_address: "Address of the terms of use",
    privacy_address: "Address of the privacy notice",
  },
  help: {
    colour:
      "Written like #1a7f64. It fills the side where people answer, and what stands on it is drawn so that it can be read.",
    line: "One line of your own words, shown on the sign-in page under your organization's name. Nothing in it can be a link or a number to call.",
    help_address: "Where somebody who cannot get in asks for help. It begins with https://.",
    terms_address: "It begins with https://.",
    privacy_address: "It begins with https://.",
  },
  theirsIs: (value: string) => `Left empty, the organization's is used: ${value}`,
  pick: "Or pick a colour",
  save: "Save",
  busy: "Saving…",
  cannot: "Only an admin changes this.",
  preview: "The sign-in page as it looks, on a phone",
  previewOfApps: (what: string) =>
    `What apps without a look of their own show: the sign-in page ${what}.`,
  previewOfApp: (what: string) => `The sign-in page of this app ${what}.`,
  follows:
    "A colour shows here before you save it, and everything else once it is saved. Nothing in it can be pressed.",
} as const;
