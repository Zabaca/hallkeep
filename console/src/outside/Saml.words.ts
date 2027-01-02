/** A login by SAML: a customer's own server (ticket 45). */
export const words = {
  add: {
    title: "Add your company's own server, by SAML",
    for: "For Entra ID, Okta, Google Workspace, Keycloak, AD FS and others. If yours can do OpenID Connect too, take that: it changes its keys by itself.",
    name: "What stands on the button",
    nameHelp: "Such as your company's name.",
    noName: "Give what stands on the button.",
    submit: "Add it, turned off",
  },
  list: "Your company's own server, by SAML",
  under: {
    missing: "Off. Not everything of your server is here yet.",
    untried: "Off. Nobody has tried it since it was last changed.",
    ready: (when: string) => `Off. It was tried ${when}.`,
    on: "On. People sign in with it.",
  },
  ours: {
    title: "Put these into your server",
    again: "What to put into your server",
    where: "Where it adds an app by hand. Many read the first and need nothing else.",
    list: "For your server",
    metadata: "Our metadata",
    each: "It asks for them one at a time",
    eachList: "For your server, one at a time",
    id: "Our ID",
    idNote: "Also called entity ID, identifier or audience.",
    answers: "Where answers go",
    answersNote: "Also called ACS URL, reply URL or single sign-on URL.",
    stays:
      "Have it tell Hallkeep people by an ID that never changes, not by their email address. An address can go to somebody else one day, and whoever has it then comes in as the person before them.",
  },
  theirs: {
    title: "Tell Hallkeep about your server",
    metadata: "Its metadata: the link, or the text of the file",
    metadataHelp: "Nothing is saved until you say so.",
    read: "Read it",
    reading: "Reading…",
    nothing: "Paste the link or the text of the file first.",
    from: (what: string) => `Read from ${what}. Nothing is saved yet.`,
    pasted: "what you pasted",
    calls: (issuer: string) => `It calls itself ${issuer}.`,
    at: (address: string) => `People sign in at ${address}.`,
    look: (host: string) => `Look at this address: is ${host} your company's?`,
    signs: (dates: readonly string[]) =>
      dates.length === 1
        ? `It signs with one certificate, good until ${dates[0]}.`
        : `It signs with ${dates.length} certificates, good until ${dates.join(" and ")}.`,
    leftOut: (fingerprints: readonly string[]) =>
      `Left out: ${fingerprints.join(" and ")}. Somebody said here that others may have ${fingerprints.length === 1 ? "its key" : "the key of each"}, so no login takes that anew.`,
    takeOut: "Take it out at your server, and see that it signs with the other one.",
    stillThere: (fingerprints: readonly string[]) =>
      `Still there: ${fingerprints.join(" and ")}. Somebody said here that others may have ${fingerprints.length === 1 ? "its key" : "the key of each"}, and this login goes on believing it. Take it away further down on this page, and say that somebody else may have its key.`,
    notNamed: (fingerprints: readonly string[]) =>
      `These stay too, though they are not in there: ${fingerprints.join(" and ")}. Take away what your server uses no more.`,
    noneLeft:
      "No other certificate is in there. Have your server make a new key, and read it again.",
    another: (issuer: string) =>
      `This is another server: it calls itself ${issuer}. Add another login for it.`,
    save: "Save it",
    saving: "Saving…",
    saved: "Saved. Now try it.",
    meanwhile: (issuer: string, address: string) =>
      `Somebody else saved a server here meanwhile, and nothing of yours was saved. What stands here now calls itself ${issuer}, and people sign in at ${address}. Look whether that is yours.`,
    sameServer: (title: string) =>
      `The login "${title}" leads to this server already, and a server has one login here. Use that one, and remove this.`,
    byHand: "No metadata? Type these three.",
    issuer: "What it calls itself",
    issuerHelp: "Also called issuer or entity ID. It cannot be changed later.",
    signIn: "Where people sign in",
    signInHelp: "Also called SSO URL or login URL. It begins with https://.",
    certificate: "Its certificate",
    certificateHelp:
      "The one that it signs with, from your server's own settings. It begins with -----BEGIN CERTIFICATE-----.",
    all: "Give all three.",
  },
  /** What was pasted is not what the field is for, and was not sent. */
  pasted: {
    key: "This is a private key. Hallkeep has not sent it anywhere, and never needs it.",
    keyFix:
      "Paste the certificate or the metadata. If the key was pasted anywhere else, have your server make a new one.",
    noCertificate: "This is not a certificate. Hallkeep has not sent it anywhere.",
    noCertificateFix:
      "If it is a private key, never give it to anybody. The certificate begins with -----BEGIN CERTIFICATE-----, and your server's own settings show it.",
    noneInside:
      "Something in this file is not metadata, or a certificate in it is not one. Hallkeep has not sent it anywhere.",
    noneInsideFix:
      "It may be a private key: never give that to anybody. Take the file from your server's own settings, whole and with nothing after it.",
    noMetadata: "This is neither a link nor metadata. Hallkeep has not sent it anywhere.",
    noMetadataFix:
      "A link begins with https://, and the text of the file with <. Your server's own settings have both. If this is a private key, never give it to anybody.",
  },
  trying: {
    note: "It opens in a tab of its own. Nobody is signed in and nothing is connected by it. When you are back here, this page says that it was tried.",
    no: "If your server shows a page of its own that says no, it does not know Hallkeep yet. Compare our ID there, letter for letter.",
    on: "People sign in by it, and nobody has tried it as it is now.",
  },
  on: {
    notAudited: "New, not audited.",
    notAuditedMore:
      "Reading SAML is where login servers have been broken most often. This was tried against the known attacks, and by AI agents that its makers set on breaking it. Nobody from outside has audited it yet. If your server can do OpenID Connect, use that.",
    read: "Read who put each of these here before you turn it on.",
    list: "What it takes answers by",
    signed: "It signed your try.",
    sameKey: "It has the same key as the one that signed your try.",
    unsigned:
      "It did not sign your try, so nothing shows that it is your server's. Whoever has its key can come in as anybody who is connected. Take it away below if you do not know it.",
    authority:
      "It says that it may sign other certificates. Many servers say so of their own, but if it is an authority's, whoever has the authority's key can come in too.",
    stays: "I know this certificate, and it stays",
    address: "People sign in there.",
    added: (who: string, when: string) => `Added ${when} by ${who}.`,
    set: (who: string, when: string) => `Set ${when} by ${who}.`,
    later: "That was after the login was last turned on.",
    addresses:
      "Your server tells people apart by their email address. I make sure that an address never goes to somebody else, or I take them out here first.",
    you: "you",
    person: (name: string, address: string) => (address === "" ? name : `${name} (${address})`),
    noAddress: (name: string) => `"${name}", whose address is not known here`,
    before: (names: string) => `, before that ${names}`,
    left: (who: string, when: string) => `${who}, who left on ${when}`,
    nameless: (when: string) => `somebody who left on ${when} and whose name was taken out since`,
    keyOfLeft:
      "Whoever left may still have its key, and whoever has it can come in as anybody who is connected.",
    addressOfLeft: "Whoever left chose this address, so see that it is still your server's.",
    word: (who: string, person: string) => `${who}, on the word of ${person}`,
    anothers: (name: string) =>
      `${name} made the last try, and could have made it with a certificate of their own. So try it yourself, and turn it on then.`,
    somebody: "Somebody else",
    sayEach: "Say of each certificate that did not sign that it stays, or take it away below.",
    sayAddresses: "Say what you do about email addresses that go to somebody else.",
  },
  certificates: {
    title: "Certificates that Hallkeep takes answers by",
    signed: (when: string) => `Last signed ${when}.`,
    signedTry: (when: string) =>
      `Last signed ${when}, in a try by somebody who is no owner, which does not show that your server uses it.`,
    unsigned: "Has not signed anything yet.",
    marked:
      "Somebody said here that others may have its key, and this login goes on believing it. Take it away, and say that somebody else may have its key.",
    notMarked: (fingerprints: readonly string[]) =>
      `Nobody said so of this one. Of ${fingerprints.join(" and ")} somebody did, and it stays when this one goes. If that is the one you mean, keep this and take that away: no login here takes this one's key again after it.`,
    until: (date: string) => `Until ${date}.`,
    ended: (date: string) => `Ended on ${date}. Answers are still taken by it.`,
    added: (date: string) => `Added on ${date}.`,
    next: "Is your server about to use a new one? Add it here first and leave the old one. Nobody notices. Take the old one out once somebody came in by the new one, which this page says of it.",
    one: "Add one",
    field: "The new certificate",
    fieldHelp: "It begins with -----BEGIN CERTIFICATE-----.",
    warning:
      "Whoever has the key to this certificate can come in as anybody here who uses this login, as an owner too. Take it from your server's own settings, not from a message.",
    add: "Add it",
    adding: "Adding…",
    addedNow: "The certificate is added.",
    none: "Paste the certificate first.",
    ownerAdds:
      "People come in by this login, so only an owner adds a certificate. Send them the link of this page.",
    take: "Take away",
    takeSaid: (fingerprint: string) => `Take away ${fingerprint}`,
    takeTitle: (fingerprint: string) => `Take away ${fingerprint}?`,
    why: "Why?",
    replaced: "Our server uses another one now",
    known: "Somebody else may have its key",
    replacedNote: "Nobody is signed out.",
    knownNote:
      "Every certificate of this login with that key goes, and no login here ever takes one with it anew. Nobody can undo that. Another login that has one already keeps it, and is named here afterwards. Everybody who came by this login signs in again. Apps are told nothing: somebody who is in one stays there until it asks again. Then see whom it let in, and end their sessions in the apps themselves.",
    noWhy: "Say why.",
    takeIt: "Take it away",
    taking: "Taking away…",
    keep: "Keep it",
    taken: "The certificate is taken away.",
    still: {
      at: "A certificate with that key is still at ",
      and: " and ",
      on: ", so whoever has the key can come in there. Take it away there too.",
      off: ", where nobody comes in while it is off. Take it away there before it is turned on.",
      tab: "Each opens in a tab of its own.",
    },
    last: "It is the only one. Turn the login off before taking it away. If somebody else may have its key, do that now.",
    goneAlready: (fingerprint: string) =>
      `Somebody else took ${fingerprint} away meanwhile. The audit log says why. If somebody else may have its key and that is not why it went, turn the login off: whoever came in by it alone then signs in again.`,
    allTheSame: "Take it away all the same.",
    staysUnsigned:
      "What stays has never signed anything. Nobody may come in by this login until your server uses it.",
    staysOlder: (gone: string, stays: string) =>
      `This one last signed ${gone}, and what stays last signed ${stays}. If your server still uses this one, nobody may come in by this login until it uses what stays.`,
    staysUnshown: (gone: string | undefined, stays: string) =>
      `${gone === undefined ? "This one never signed anything" : `This one last signed ${gone}`}. What stays last signed ${stays}, but in a try by somebody who is no owner, which does not show that your server uses it.`,
    tryBefore: "An owner can try the login before this one goes.",
    tryAfter: "Have an owner try the login right after.",
    offFirst:
      "No other key is left here, and the login is on. So turn the login off now, and then take this one away.",
    onlyOwnerAdds:
      "No certificate would be left, and people are connected to this login, so only an owner can put one back.",
  },
  settings: {
    signIn: "Where people sign in",
    address: "The attribute that holds their email address",
    addressHelp: "By the name that your server gives it. Leave it empty for none.",
    name: "The attribute that holds their name",
    ownerSignIn: "While somebody is connected by it, only an owner changes where people sign in.",
    moves:
      "Everybody who came in by this login is signed out when you save this address. Apps are told nothing: somebody who is in one stays there until it asks again. Nobody has tried the address: try it on this page right after.",
    issuer: "What it calls itself",
    host: "Where people sign in",
  },
  removeLost: "Its settings and its certificates. One that is made again has another ID.",
} as const;
