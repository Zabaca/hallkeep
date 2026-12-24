// A little script for the design only: theme, copy, and the few things that open or change.
const root = document.documentElement;
const saved = (() => { try { return localStorage.getItem("hall-theme"); } catch { return null; } })();
if (saved) root.dataset.theme = saved;
const $ = (s, el = document) => el.querySelector(s);
const $$ = (s, el = document) => [...el.querySelectorAll(s)];

function show(name) {
  root.dataset.state = name;
  for (const el of $$("[data-when]")) el.hidden = el.dataset.when !== name;
  for (const door of $$("[data-door]")) door.className = door.className.replace(/\b(open|jam|shut)\b/, name === "fixed" ? "open" : "jam");
}

document.addEventListener("click", (e) => {
  const b = e.target.closest("button");
  if (!b) return;
  if (b.matches(".themer")) {
    const dark = root.dataset.theme ? root.dataset.theme === "dark" : matchMedia("(prefers-color-scheme: dark)").matches;
    root.dataset.theme = dark ? "light" : "dark";
    try { localStorage.setItem("hall-theme", root.dataset.theme); } catch {}
  }
  if (b.dataset.copy !== undefined) {
    const word = b.textContent;
    navigator.clipboard?.writeText(b.dataset.copy).catch(() => {});
    b.textContent = "Copied";
    setTimeout(() => { b.textContent = word; }, 1400);
  }
  if (b.dataset.show) { show(b.dataset.show); const to = $(`[data-when="${b.dataset.show}"]`); to?.setAttribute("tabindex", "-1"); to?.focus({ preventScroll: false }); }
  if (b.dataset.say) {
    const box = b.closest("[data-answer]");
    box.dataset.was = box.innerHTML;
    box.innerHTML = `<p class="done" role="status"><span>${b.dataset.say}</span><button class="btn sm" type="button" data-back>Take it back</button></p>`;
    $("[data-back]", box).focus();
  }
  if (b.dataset.back !== undefined) { const box = b.closest("[data-answer]"); box.innerHTML = box.dataset.was; }
  if (b.dataset.only !== undefined) {
    for (const x of $$("button", b.parentElement)) x.setAttribute("aria-pressed", x === b);
    for (const li of $$("[data-kind]")) li.hidden = b.dataset.only !== "" && li.dataset.kind !== b.dataset.only;
  }
  if (b.dataset.enter !== undefined) { $(".entry").classList.add("in"); $(".behind .door").classList.replace("shut", "open"); b.textContent = "Welcome in"; }
});

$("[data-find]")?.addEventListener("input", (e) => {
  const q = e.target.value.trim().toLowerCase();
  for (const li of $$("[data-kind]")) li.hidden = !li.textContent.toLowerCase().includes(q);
});

const chooser = $("[data-chooser]");
if (chooser) {
  const draw = () => {
    const on = $$("[data-n]:checked", chooser);
    const n = on.reduce((t, i) => t + Number(i.dataset.n), 0);
    const app = $("[name=app]:checked", chooser)?.value ?? "The app";
    $("#p-heads").innerHTML = "<i></i>".repeat(n);
    $("#p-who").textContent = n ? (n === 1 ? "1 person" : `${n} people`) : "Nobody yet";
    $("#p-app").textContent = app;
    $("#p-door").className = `door ${n ? "open" : "shut"}`;
    $("#p-say").textContent = n ? `${on.map((i) => i.value).join(", ").replace(/, ([^,]*)$/, " and $1")} will have a way into ${app}. Nobody else will.` : `The door to ${app} stays shut until you choose someone.`;
  };
  chooser.addEventListener("change", draw);
  draw();
}

const state = location.hash.slice(1);
if ($(`[data-when="${state}"]`)) show(state);
if (state === "advanced") $("details.adv").open = true;
if (state === "another") $(".entry details").open = true;
