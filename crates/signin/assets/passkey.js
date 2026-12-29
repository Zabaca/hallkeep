// Makes and uses passkeys, which browsers offer to scripts and to nothing else.
// A form says with data-passkey whether a new one is made or one is used, and with data-steps where
// the two steps are. What goes wrong is said on the page, beside the field it is about.

const form = document.querySelector("form[data-passkey]");
// Where there is a way without a passkey too, the button for one says so by its name. The other sends the form.
const besides = form.querySelector("button[name=passkey]");
const button = besides ?? form.querySelector("button");
const trouble = form.querySelector(".trouble");
const { passkey, issuer, steps, form: token } = form.dataset;
let busy = false;

// Whether they came to a field or typed in one since they pressed the button. An answer that comes then does
// not move them, or they would go on typing in another field.
const typedIn = "input:not([type=radio])";
let begun = false;
for (const kind of ["focusin", "input"]) {
  form.addEventListener(kind, ({ target }) => {
    if (target.matches(typedIn)) begun = true;
  });
}
const isTyping = () => begun && document.activeElement.matches(typedIn);

const toBytes = (text) =>
  Uint8Array.from(atob(text.replaceAll("-", "+").replaceAll("_", "/")), (c) => c.charCodeAt(0));
const toText = (bytes) =>
  btoa(String.fromCharCode(...new Uint8Array(bytes)))
    .replaceAll("+", "-")
    .replaceAll("/", "_")
    .replaceAll("=", "");

/** Something to tell the person. */
class Told extends Error {
  constructor(title, detail, more = {}) {
    super(title);
    Object.assign(this, { title, detail, ...more });
  }
}

const NO_ANSWER = new Told(
  "Hallkeep did not answer",
  "Nothing was done. Check your connection and press the button again.",
);

/** The last step got no answer, so what it was to do may be done: a new passkey may work already. */
function mayBeDone() {
  const { look } = form.dataset;
  return new Told(
    "Hallkeep did not answer",
    look
      ? "Your new passkey may be kept all the same. Look before you make another."
      : "It may be done all the same, and your new passkey work already. Try signing in with it before you press again.",
    { go: look ? ["See your passkeys", look] : ["Sign in", `${issuer}/sign-in`] },
  );
}

async function send(step, data) {
  let response;
  let answer;
  try {
    response = await fetch(`${steps}/${step}`, {
      method: "POST",
      headers: { Accept: "application/json", "Content-Type": "application/json" },
      body: JSON.stringify({ form: token, data }),
    });
    answer = await response.json();
  } catch {
    throw NO_ANSWER;
  }
  if (!response.ok) throw new Told(answer.title, answer.detail, answer);
  return answer;
}

const known = (list) => (list ?? []).map((one) => ({ ...one, id: toBytes(one.id) }));

async function make(options) {
  const made = await navigator.credentials.create({
    publicKey: {
      ...options,
      challenge: toBytes(options.challenge),
      user: { ...options.user, id: toBytes(options.user.id) },
      excludeCredentials: known(options.excludeCredentials),
    },
  });
  return {
    id: made.id,
    rawId: toText(made.rawId),
    type: made.type,
    response: {
      attestationObject: toText(made.response.attestationObject),
      clientDataJSON: toText(made.response.clientDataJSON),
    },
  };
}

async function use(options) {
  const used = await navigator.credentials.get({
    publicKey: {
      ...options,
      challenge: toBytes(options.challenge),
      allowCredentials: known(options.allowCredentials),
    },
  });
  const { authenticatorData, clientDataJSON, signature, userHandle } = used.response;
  return {
    id: used.id,
    rawId: toText(used.rawId),
    type: used.type,
    response: {
      authenticatorData: toText(authenticatorData),
      clientDataJSON: toText(clientDataJSON),
      signature: toText(signature),
      userHandle: userHandle && toText(userHandle),
    },
  };
}

/** What a browser says when no passkey came of it, in words. */
function inWords(error) {
  if (error instanceof Told) return error;
  if (error.name === "InvalidStateError") {
    return new Told(
      "This device already has a passkey for you",
      "Sign in with it, or choose another device to keep a new one on.",
    );
  }
  return new Told(
    "No passkey was used",
    "The window was closed, took too long, or this device has none for here. Press the button to try again.",
  );
}

function clear() {
  trouble.hidden = true;
  trouble.replaceChildren();
  for (const wrong of form.querySelectorAll(".wrong")) wrong.remove();
  for (const input of form.querySelectorAll("[aria-invalid]")) {
    input.removeAttribute("aria-invalid");
    describe(input);
  }
}

/** A field is read out with its hint and with what is wrong with it. */
function describe(input) {
  const about = [`${input.id}-hint`, `${input.id}-wrong`].filter((id) => document.getElementById(id));
  if (about.length > 0) input.setAttribute("aria-describedby", about.join(" "));
  else input.removeAttribute("aria-describedby");
}

/** A page can be older than what it is about. Then it is opened again, and asks what there is to ask by now. */
function ofToday(error) {
  const go = ["Open it again", location.href];
  if ((error.fields ?? []).some(({ name }) => !form.elements.namedItem(name))) {
    return new Told("This page is out of date", "Nothing was changed.", { go });
  }
  return error.code === "recovery_asks_now" ? Object.assign(error, { go }) : error;
}

function tell({ title, detail, fields = [], reference, go }) {
  const stays = isTyping();
  const marked = fields.map(({ name, message }) => {
    const found = form.elements.namedItem(name);
    // A choice is several inputs of one name, and what is wrong with it stands below them all.
    const input = found instanceof RadioNodeList ? found[0] : found;
    const wrong = document.createElement("p");
    wrong.className = "wrong";
    wrong.id = `${input.id}-wrong`;
    // Whoever is not led to the field would not hear of it.
    if (stays) wrong.setAttribute("role", "alert");
    wrong.textContent = message;
    const choice = input.closest("fieldset");
    if (choice) choice.append(wrong);
    else input.after(wrong);
    input.setAttribute("aria-invalid", "true");
    describe(input);
    return input;
  });
  if (marked.length > 0) {
    if (!stays) marked[0].focus();
    return;
  }
  const strong = document.createElement("b");
  strong.textContent = title;
  const number = reference
    ? ` If you ask someone for help, give them this number: ${reference}.`
    : "";
  trouble.replaceChildren(strong, detail + number);
  if (go) {
    const link = document.createElement("a");
    [link.textContent, link.href] = go;
    trouble.append(" ", link);
  }
  trouble.hidden = false;
  if (!stays) trouble.focus();
}

function check() {
  if (location.origin !== issuer) {
    throw new Told("This is not Hallkeep's own address", `Open ${issuer} instead.`);
  }
  if (!window.PublicKeyCredential) {
    throw new Told(
      "This browser cannot use passkeys",
      "Open this page in an up to date Chrome, Edge, Firefox or Safari.",
    );
  }
}

form.addEventListener("submit", async (event) => {
  if (besides && event.submitter !== besides && !busy) return;
  event.preventDefault();
  if (busy) return;
  busy = true;
  begun = false;
  button.setAttribute("aria-disabled", "true");
  clear();
  try {
    check();
    // A page with nothing to fill in sends nothing.
    const data = "empty" in form.dataset ? null : Object.fromEntries(new FormData(form));
    const { step, options } = await send("start", data).catch((error) => {
      // A page that wants a sign-in from a moment ago: there and back, with what was typed.
      if (error.code === "sign_in_again" && form.dataset.again) {
        location.assign(form.dataset.again);
      }
      throw error;
    });
    const credential = await (passkey === "new" ? make(options) : use(options));
    const { go } = await send("finish", { step, credential }).catch((error) => {
      throw error === NO_ANSWER && passkey === "new" ? mayBeDone() : error;
    });
    location.assign(go);
    return;
  } catch (error) {
    tell(ofToday(inWords(error)));
  }
  busy = false;
  button.removeAttribute("aria-disabled");
});

// Coming back to a page that was left while it worked, the button is ready again.
window.addEventListener("pageshow", (event) => {
  if (event.persisted) location.reload();
});
