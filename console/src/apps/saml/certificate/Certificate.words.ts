const count = (n: number) => `${n} ${n === 1 ? "app" : "apps"}`;
const listed = new Intl.ListFormat("en-GB");
/** So many of them, and each by its title. */
const these = (titles: readonly string[]) => `${count(titles.length)} (${listed.format(titles)})`;
const SINCE = "More was changed since. How it is now stands below.";

export const words = {
  title: "The certificate that apps trust",
  what: "the certificate",
  none: "There is no certificate yet. It is made with the first app that uses SAML.",
  /** What apps call it, since that is what somebody looks for in the settings of one. */
  purpose:
    "Hallkeep signs each sign-in to an app with SAML, and the app checks it with this certificate. It goes into the app's own settings for SAML or single sign-on, where many call it the IdP certificate or the X.509 certificate.",
  pages: "The name of an app opens its page here.",
  /** After what was done, when something else was done too before it could be said. */
  since: (done: string) => `${done} ${SINCE}`,
  good: (day: string) => `It is good until ${day}.`,
  goodNow: (day: string) => `Good until ${day}`,
  stayingNow: (n: number) => `${count(n)} still ${n === 1 ? "uses" : "use"} the old one`,
  closedNow: "It does not open, so people cannot sign in",
  oneClosedNow: "One of the two does not open",
  endsNow: (day: string, over: boolean) => `One that apps use ${over ? "ended" : "ends"} on ${day}`,
  twoNow: "Some apps use the old one, and some the new one",

  /** Whether each has it is not known here, and after all went over at once none does. */
  trust: (n: number, opens: boolean) => {
    if (n === 0) return "No app uses SAML now.";
    if (!opens) return `${count(n)} ${n === 1 ? "uses" : "use"} SAML:`;
    return n === 1
      ? "1 app is answered with it. If the app does not have it, it lets nobody in. If it still has an older one, it trusts that one too."
      : `${count(n)} are answered with it. An app that does not have it lets nobody in. One that still has an older one trusts that one too.`;
  },
  fingerprint: "Fingerprint",
  certificate: "certificate",
  file: "hallkeep-certificate.pem",
  save: "Save it as a file",

  when: "Change it when it ends soon, or when somebody may have the key that belongs to it.",
  make: "Make a new certificate",
  making: "Making…",
  /** passport-saml-metadata, as it comes, does it. */
  notices:
    "Each app stays with the old one until you change it, and people notice nothing. One kind of app is different: it reads our metadata again by itself and keeps only the last certificate. Then it lets nobody in until you change it here, so change that one first.",
  /** Said before it is made. */
  canGo:
    "From then on there are two, until you end one. As long as no app uses the new one, you can take it away again.",
  made: "A new certificate is there, and no app uses it.",
  use: "Begin to use it",
  using: "Beginning…",
  drop: "Take it away again",
  dropping: "Taking it away…",
  dropped: "The new certificate is gone. Nothing else is changed.",
  begun:
    "The new certificate is made. Each app still uses the old one. If one lets nobody in from now on, it took the new certificate by itself: change that one first.",
  begunAlone: "The new certificate is made. No app used the old one.",
  isMade: "The new certificate is made.",
  isDropped: "The new certificate is gone.",

  how: (n: number, all: number) =>
    `${n} of ${count(all)} ${n === 1 || all === 1 ? "uses" : "use"} the new certificate`,
  all: (n: number) =>
    n === 0
      ? "No app uses the old certificate"
      : n === 1
        ? "The 1 app is answered with the new certificate"
        : `All ${n} apps are answered with the new certificate`,
  list: "Apps that use SAML",
  isNew: "The new one",
  isNewSince: (when: string) => `The new one, since ${when}`,
  isOld: "The old one",
  off: "It is turned off",
  /** People of other organizations may be able to, and that is not said. */
  unused: (organization: string) => `Nobody of ${organization} can use it`,
  added: "An app that is added now gets the new one.",
  addedOld: "An app that is added now gets the old one.",
  giveAdded: "Give the new one to apps that are added",
  givenAdded:
    "An app that is added now gets the new certificate. Nothing is changed for the others.",
  isGiven: "The new certificate was given to apps that are added.",
  oldEnds: (day: string) => `The old one ends on ${day}.`,

  change: (app: string) => `Change ${app}`,
  stay: (app: string) =>
    `Stay signed in to ${app} as its admin, in another window, until you have tried it.`,
  put: (app: string) => `Put this certificate into ${app}.`,
  two: "It takes two: put it beside the old one. Nobody is shut out.",
  one: "It takes one: put it in place of the old one. From then until the next step nobody new gets in. Whoever is in stays in.",
  reads: "It reads the metadata address: it may have the new one already. Look which one it shows.",
  hasIt: (app: string) => `${app} has it: use the new one`,
  changing: "Changing…",
  after: (app: string) => `Then open ${app}, and see that it lets you in.`,
  changed: (app: string) =>
    `${app} is answered with the new certificate now. Open it, and see that it lets you in. If it does not, go back: the old certificate and the button for it stand at ${app} below.`,
  /** Of one that others can open, and whoever reads this cannot. */
  changedByOthers: (app: string) =>
    `${app} is answered with the new certificate now. You have no access to it, so ask somebody who has whether it lets them in. If it does not, go back: the old certificate and the button for it stand at ${app} below.`,
  isChanged: (app: string) => `${app} was put on the new certificate.`,
  changedUntried: (app: string, organization: string) =>
    `${app} is answered with the new certificate now. Nobody of ${organization} can use it, so it cannot be tried from here.`,
  afterByOthers: (app: string) =>
    `Then ask somebody who has access to ${app} whether it lets them in. You have none.`,
  afterUntried: (app: string, organization: string) =>
    `Nobody of ${organization} can use ${app}, so it cannot be tried from here.`,
  open: (app: string) => `Open ${app}`,
  back: (app: string) => `Put ${app} back to the old one`,
  /** One that takes a single certificate has the new one in the place of the old. */
  needsOld: (app: string) => `If ${app} has only the new one, first put the old one into it again`,
  goingBack: "Putting it back…",
  neverOld: "It was added with the new one and never had the old one.",
  isBack: (app: string) => `${app} was put back to the old certificate.`,
  wentBack: (app: string) => `${app} is answered with the old certificate again.`,

  finish: (n: number) =>
    n === 0
      ? "Nothing uses the old one. End it here."
      : `${n === 1 ? "If the app does not have this one yet, it" : "An app that does not have this one yet"} lets nobody in. Take the old certificate out of ${n === 1 ? "the app if it" : "each app that"} has both, then end it here.`,
  end: "End the old certificate",
  endTitle: "End the old certificate?",
  endLost: "There is no way back to it: an app that does not have the new one lets nobody in.",
  endYes: "Yes, end the old one",
  ending: "Ending…",
  keep: "Keep the old one",
  isEnded: "The old certificate is ended.",
  ended: "The old certificate is ended. One is left, and every app is answered with it.",

  somebody: "Somebody may have the key",
  /** Said first, since ending the key here does not stop it. */
  theft: (n: number) =>
    `With it they can sign in to ${n === 1 ? "this app" : "these apps"} as anybody, until the old certificate is out of the app. Only you can take it out, in ${n === 1 ? "the app itself" : "each app"}:`,
  /** `one` is what it is called, when it is one alone. */
  know: (n: number, one: string | undefined) =>
    `I know that nobody gets in to ${one === undefined ? `these ${n} until each` : `${one} until it`} has the new one`,
  knowNote: "Whoever is in an app already stays in, and so does somebody who came in with the key.",
  tickFirst: "Tick this first.",
  allNow: (n: number, one: string | undefined, isLast: boolean) =>
    isLast
      ? "Yes, make a new one and end the old key"
      : n === 0
        ? "Yes, end the old key now"
        : `Yes, change ${one ?? `all ${n}`} now and end the old key`,
  still: (apps: string) => `These still use the old one: ${apps}.`,
  otherKey:
    "This is about the old one. If somebody may have the key of the new one, end the old one first. Then this stands here for the one that is left.",
  /**
   * `all` trusted it, and `changed` are those that went over by this, which do not have the new one. `stolen` are the
   * fingerprints: two, when somebody pressed twice since they were not told that the first was ended. `isBelow` as
   * long as the new one is the one that stands there.
   */
  outNow: (
    all: readonly string[],
    changed: readonly string[],
    stolen: readonly string[],
    isBelow = true,
  ) => {
    if (all.length === 0) return "The old key is ended. No app trusted it.";
    const which =
      stolen.length === 0
        ? "its certificate"
        : stolen.length === 1
          ? `the certificate with the fingerprint ${stolen[0]}`
          : `the certificates with the fingerprints ${stolen.join(" and ")}`;
    const out = `The old key is ended here. Take ${which} out of ${all.length === 1 ? all[0] : `every app that may still have it: ${all.join(", ")}`}. Until then, whoever has the key can sign in there as anybody.`;
    if (!isBelow) return `${out} ${SINCE}`;
    if (changed.length === 0) {
      return `${out} An app that does not have the new certificate, which stands below, lets nobody in.`;
    }
    const those =
      changed.length < all.length || all.length === 1 ? changed.join(", ") : "each of them";
    return `${out} Then put the new certificate, which stands below, into ${those}: before that nobody gets in there.`;
  },
  halfway:
    'The old key is not ended yet. The button under "Somebody may have the key" goes on where it stopped.',
  /** The other one does not open, so nobody can go over to it and the button is not there. */
  halfwayShut: "The old key is not ended yet. End the one that does not open first.",
  shutFirst: (isNew: boolean) =>
    `The ${isNew ? "new" : "old"} certificate does not open, so no app can go over to it. End that one first, with the button above. Then this can be done here.`,
  otherShut: {
    title: "The other certificate does not open",
    detail:
      "No app can go over to it, and without this one nobody would get in. Nothing was ended.",
    fix: "End the one that does not open first. Then press this again.",
  },
  opensAgain: {
    title: "It opens again",
    detail: "Whoever runs Hallkeep has mended the key. Nothing was ended.",
    fix: "Nothing else is to be done: apps are answered with it as before.",
  },
  appsChanged: {
    title: "The apps have changed since you read this",
    detail:
      "One was added, or was put on another certificate. This press ended nothing, and no app was changed by it.",
    fix: "Look at the apps below again, and then press once more.",
  },

  shut: {
    /** `stop` are those that nobody gets in to. */
    none: (n: number) =>
      `${n === 1 ? "Its key does" : "There are two certificates, and the keys of both do"} not open, so nobody can sign in to an app with SAML.`,
    one: (isNew: boolean, signs: boolean, stop: readonly string[]) => {
      const added = signs ? " Nobody would get in to an app that is added now." : "";
      const which = `The key of the ${isNew ? "new" : "old"} certificate does not open.`;
      return stop.length === 0
        ? `${which} No app is answered with it, so nobody is kept out.${added}`
        : `${which} Nobody can sign in to ${these(stop)}, which ${stop.length === 1 ? "is" : "are"} answered with it.${added}`;
    },
    first:
      "Whoever runs Hallkeep finds in its log why. If they can mend it, all goes on as it was, and nothing is to be done here. Only if the key is lost for good, go on here.",
    end: (isNew: boolean) => `End the ${isNew ? "new" : "old"} certificate, which does not open`,
    renew: (n: number) =>
      n === 0
        ? "Make a new certificate"
        : `Make a new certificate and change ${n === 1 ? "the 1 app" : `all ${n} apps`} now`,
    title: (n: number) =>
      n === 1 ? "End the certificate that does not open?" : "End both certificates?",
    gone: (n: number) =>
      `${n === 1 ? "It does" : "They do"} not come back, also when the key ring is found later.`,
    /** `isLeft` when there is another one that opens. */
    stops: (stop: readonly string[], isLeft: boolean) =>
      stop.length === 0
        ? "No app stops: none is answered with it."
        : `${these(stop)}: nobody gets in until you put the ${isLeft ? "other" : "new"} certificate into ${stop.length === 1 ? "it" : "each"}.`,
    yes: (n: number) => (n === 1 ? "Yes, end it" : "Yes, end both"),
    keep: (n: number) => (n === 1 ? "Keep it" : "Keep both"),
    ended: (stop: readonly string[]) =>
      stop.length === 0
        ? "The certificate that did not open is ended. One is left."
        : `The certificate that did not open is ended. ${these(stop)} ${stop.length === 1 ? "is" : "are"} answered with the one that stands below. Put it into ${stop.length === 1 ? "the app if it does" : "each app that does"} not have it: before that nobody gets in there.`,
    isEnded: "The certificate that did not open is ended.",
  },

  gone: {
    title: "Ended here",
    what: "An app trusts a certificate until it is taken out of the app itself, also when it was ended here. Until then, whoever has the key to it can sign in there as anybody. If you cannot say that nobody has it, look in each app.",
    list: "Certificates that were ended",
    on: (when: string) => `Ended ${when}.`,
    /** An app that shows what it has can show this, where it shows no fingerprint or another kind of one. */
    name: "The name in it:",
    older: "Older ones are in the log.",
  },

  owed: {
    ends: (day: string, over: boolean, apps: number | undefined) =>
      `The certificate that ${apps === undefined ? "your apps trust for SAML" : `${count(apps)} still ${apps === 1 ? "uses" : "use"}`} ${over ? "ended" : "ends"} on ${day}. ${over ? "Those that look at the date let nobody in." : "From then on, those that look at the date let nobody in."}`,
    left: (n: number | undefined) =>
      n === undefined
        ? "Some apps use the old certificate for SAML, and some the new one."
        : `${count(n)} still ${n === 1 ? "uses" : "use"} the old certificate.`,
    closed: (n: number) =>
      n === 0
        ? "Nobody can sign in to an app with SAML: the key that they trust does not open."
        : `Nobody can sign in to ${count(n)}: the key that ${n === 1 ? "it trusts" : "they trust"} does not open.`,
    oneClosed:
      "One of the two certificates for SAML does not open. Nobody can sign in to the apps that use it.",
    look: "See the certificate",
  },
} as const;
