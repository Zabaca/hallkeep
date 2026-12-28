// Works out a sum while somebody fills in a form, so that a program which fills in thousands has work to do too.
//
// The page has <form data-sum="where to ask for one"> with two hidden fields, "sum" and "answer", and an element
// with data-sum-says and role="status" for what is going on. What the page says to whoever has no script stands
// in an element with data-sum-without, which this hides, and shows again when it cannot do its work.

{
  const form = document.querySelector("form[data-sum]");
  const says = document.querySelector("[data-sum-says]");
  const without = document.querySelector("[data-sum-without]");
  const { sum, answer } = form.elements;
  /** How many are tried at once. A browser that has threads for it uses them, and no other is slower by it. */
  const LANES = 4;
  /** Before it is too late by this much, another is asked for: the form still has to get there. */
  const SPARE = 30_000;

  /** The one that is being worked out or is done, and until when it is good. */
  let working;
  let goodUntil = 0;
  let isSending = false;

  const hex = (bytes) => Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");

  const find = async ({ key, wanted, numbers, rounds }) => {
    const bytes = Uint8Array.from(key.match(/../g), (pair) => Number.parseInt(pair, 16));
    const base = await crypto.subtle.importKey("raw", bytes, "PBKDF2", false, ["deriveBits"]);
    let next = 0;
    let found;
    const lane = async () => {
      while (found === undefined && next < numbers) {
        const salt = new DataView(new ArrayBuffer(4));
        salt.setUint32(0, next);
        next += 1;
        const how = { name: "PBKDF2", hash: "SHA-256", salt, iterations: rounds };
        const out = hex(new Uint8Array(await crypto.subtle.deriveBits(how, base, 256)));
        if (out.startsWith(wanted)) found = out.slice(wanted.length);
      }
    };
    await Promise.all(Array.from({ length: LANES }, lane));
    if (found === undefined) throw new Error("no number fits");
    return found;
  };

  const work = async () => {
    const asked = await fetch(form.dataset.sum, { headers: { accept: "application/json" } });
    if (!asked.ok) throw new Error(`the server answered ${asked.status}`);
    const one = await asked.json();
    goodUntil = Date.now() + one.good_for * 1000 - SPARE;
    answer.value = await find(one);
    sum.value = one.sum;
  };

  /** Begins one, unless there is one that is still good. */
  const begin = () => {
    if (working === undefined || Date.now() > goodUntil) {
      goodUntil = Number.POSITIVE_INFINITY;
      sum.value = "";
      answer.value = "";
      working = work();
      // It is told when the form is sent, and tried again then.
      working.catch(() => {
        working = undefined;
      });
    }
    return working;
  };

  without.hidden = true;
  form.addEventListener("focusin", begin);
  form.addEventListener("submit", async (event) => {
    // Whoever goes on without it is counted, and what is half done would be refused.
    if (without.contains(event.submitter)) {
      sum.value = "";
      answer.value = "";
      return;
    }
    if (sum.value !== "" && Date.now() <= goodUntil) return;
    event.preventDefault();
    // Whoever presses twice waits once.
    if (isSending) return;
    isSending = true;
    says.textContent = "One moment. Your browser is working something out that keeps programs away.";
    try {
      await begin();
      says.textContent = "";
      form.requestSubmit(event.submitter);
    } catch {
      sum.value = "";
      answer.value = "";
      says.textContent = "";
      without.hidden = false;
    } finally {
      isSending = false;
    }
  });
  // Whoever comes back to the page has spent it.
  addEventListener("pageshow", (event) => {
    if (event.persisted) goodUntil = 0;
  });
}
