// Hallkeep, direction C. Throwaway: made-up data, no server behind it.
(() => {
  const $ = (s, r = document) => r.querySelector(s);
  const $$ = (s, r = document) => [...r.querySelectorAll(s)];
  const theme = new URLSearchParams(location.search).get("theme");
  if (theme) document.documentElement.dataset.theme = theme;

  const shape = {
    person: '<circle cx="8" cy="8" r="7"/>',
    group: '<circle cx="8" cy="4" r="3.7"/><circle cx="4" cy="11.6" r="3.7"/><circle cx="12" cy="11.6" r="3.7"/>',
    app: '<rect x="1.5" y="1.5" width="13" height="13" rx="3"/>',
    agent: '<path d="M8 0l8 8-8 8-8-8z"/>',
    file: '<path d="M2 0h8l4 4v12H2z"/>',
    login: '<path d="M2 8a6 6 0 1 1 3 5.2" fill="none" stroke="currentColor" stroke-width="3"/>',
    job: '<path d="M1 8h11M8 3l5 5-5 5" fill="none" stroke="currentColor" stroke-width="2.4"/>',
  };
  const svg = (k) => `<svg viewBox="0 0 16 16" fill="currentColor" aria-hidden="true">${shape[k]}</svg>`;
  const n = (key) => `<button class="n" data-open="${key}">${svg(things[key].kind)}${things[key].name}</button>`;

  const things = {
    tom: { kind: "person", name: "Tom Okafor", id: "tom.okafor", say: () => `Tom is in ${n("it")}. Not an admin.`,
      facts: [["Can open", "7 apps"], ["Signs in with", "a passkey, added 4 March"], ["Last sign-in", "today at 08:02"]] },
    priya: { kind: "person", name: "Priya Raman", id: "priya.raman", page: "person.html", say: () => `Priya is in ${n("desk")} and ${n("marketing")}, and can use ${n("grafana")} directly.`,
      facts: [["Can open", "5 apps"], ["Signs in with", "a passkey, and codes by email"], ["Last sign-in", "today at 08:47"]] },
    mara: { kind: "person", name: "Mara Lindqvist", id: "mara.lindqvist", say: () => `This is you. You are an admin, in ${n("managers")}.`,
      facts: [["Can open", "6 apps"], ["Signs in with", "a passkey"], ["Last sign-in", "today at 07:58"]] },
    grafana: { kind: "app", name: "Grafana", id: "grafana", page: "app.html", say: () => `Charts and alerts. ${n("managers")}, ${n("it")} and ${n("priya")} can use it: 23 people in all.`,
      facts: [["Working?", '<span class="bad">3 people were turned away today</span>'], ["Address", "grafana.northwinddental.example"], ["Set by", "grafana.toml"]] },
    google: { kind: "app", name: "Google Workspace", id: "google-workspace", say: () => `Mail, calendar and files. Everyone at Northwind Dental can use it: 41 people.`,
      facts: [["Working?", "Yes, 40 sign-ins today"]] },
    slack: { kind: "app", name: "Slack", id: "slack", say: () => `Messages. Everyone at Northwind Dental can use it: 41 people.`,
      facts: [["Working?", "Yes, 38 sign-ins today"], ["When someone leaves", "Hallkeep tells Slack to deactivate their account there"]] },
    notion: { kind: "app", name: "Notion", id: "notion", say: () => `Notes and handbooks. ${n("managers")} and ${n("desk")} can use it: 30 people.`,
      facts: [["Working?", "Yes, 19 sign-ins today"], ["When someone leaves", "Remove them in Notion by hand: the plan you have there has no provisioning"]] },
    figma: { kind: "app", name: "Figma", id: "figma", say: () => `Design files. ${n("marketing")} can use it: 3 people.`,
      facts: [["Working?", "Yes, last sign-in yesterday"], ["When someone leaves", "Remove their seat in Figma by hand"]] },
    payroll: { kind: "app", name: "Payroll", id: "payroll", say: () => `Pay and leave. Only ${n("finance")} can use it: 2 people.`,
      facts: [["Working?", "Yes, last sign-in on Monday"]] },
    managers: { kind: "group", name: "Clinic managers", id: "clinic-managers", say: () => `18 people, who can use ${n("grafana")}, ${n("notion")} and ${n("slack")}.`,
      facts: [["People", "18"], ["Newest member", `${"Joined on Monday, added by it-helper"}`]] },
    it: { kind: "group", name: "Practice IT", id: "practice-it", say: () => `4 people, ${n("tom")} among them, who can use every app but ${n("payroll")}.`, facts: [["People", "4"]] },
    desk: { kind: "group", name: "Front desk", id: "front-desk", say: () => `12 people, who can use ${n("notion")} and ${n("slack")}.`, facts: [["People", "12"]] },
    marketing: { kind: "group", name: "Marketing", id: "marketing", say: () => `3 people, who can use ${n("figma")}.`, facts: [["People", "3"]] },
    finance: { kind: "group", name: "Finance", id: "finance", say: () => `2 people, who can use ${n("payroll")}.`, facts: [["People", "2"]] },
    ops: { kind: "agent", name: "ops-agent", id: "ops-agent", say: () => `An agent that ${n("tom")} runs. It may change apps, groups and access. It must ask before it makes an admin, changes the sign-in rules or adds an outside login.`,
      facts: [["This week", "9 changes, 2 things asked"], ["Its key ends", "1 March 2027"], ["Added by", "Mara Lindqvist, 2 November"]], stop: "Stop ops-agent now" },
    helper: { kind: "agent", name: "it-helper", id: "it-helper", say: () => `An agent that ${n("tom")} runs. It may invite people and put them in groups. It must ask before anything that changes who can sign in or how.`,
      facts: [["This week", "4 changes, 1 thing asked"], ["Its key ends", "31 January 2027"], ["Added by", "Tom Okafor, 18 November"]], stop: "Stop it-helper now" },
    lab: { kind: "login", name: "Riverside Lab", id: "riverside-lab", say: () => `Another company's login server. If you say yes, people with a riversidelab.example address could prove who they are there, and then sign in here.`,
      facts: [["Its address", "login.riversidelab.example"], ["They could open", "Nothing, until you choose apps for them"]] },
    file: { kind: "file", name: "grafana.toml", id: "grafana", page: "app.html", say: () => `A configuration file. It sets up ${n("grafana")}: its address and who can use it. Change the file and the app follows.`,
      facts: [["Last applied", "today at 09:40, by ops-agent"], ["Kept in", "northwind-config, a repository of yours"]] },
    riverside: { kind: "group", name: "Riverside clinic", id: "riverside-clinic", say: () => `A group that does not exist yet. ops-agent's plan would make it, with 6 people.`, page: "plan.html", facts: [["People", "6, if you apply the plan"]] },
  };
  const cmdFor = (t) => ({ person: "person", group: "group", app: "app", agent: "agent", login: "outside-login", file: "app" })[t.kind];

  // Opening a name puts its leaf beside the one that mentioned it.
  const leaves = $(".leaves");
  let from = [];
  function open(key, btn) {
    const t = things[key];
    if (!t || !leaves) return;
    const host = btn.closest(".leaf");
    while (host.nextElementSibling) {
      const next = host.nextElementSibling;
      if (next.classList.contains("pushed")) { next.remove(); from.pop(); }
      else { next.hidden = true; next.classList.add("aside"); leaves.before(next); }
    }
    $$('[aria-expanded="true"]', host).forEach((b) => b.setAttribute("aria-expanded", "false"));
    btn.setAttribute("aria-expanded", "true");
    const line = (btn.closest("[data-said]")?.dataset.said || btn.closest("p, li, dd, .told")?.textContent || "Back").replace(/\s+/g, " ").trim();
    const leaf = document.createElement("section");
    leaf.className = "leaf pushed";
    leaf.setAttribute("aria-label", t.name);
    const kind = { person: "Person", group: "Group", app: "App", agent: "Agent", login: "Outside login", file: "File" }[t.kind];
    leaf.innerHTML = `<div class="inner"><button class="from" data-close><svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="2.4" aria-hidden="true"><path d="M15 8H4M8 3L3 8l5 5"/></svg><span></span></button>
      <p class="soft">${kind}</p><h1 tabindex="-1">${t.name}</h1><p class="say" style="margin-top:14px">${t.say()}</p>
      <dl class="vals" style="margin-top:26px">${t.facts.map(([a, b]) => `<div><dt>${a}</dt><dd>${b}</dd></div>`).join("")}</dl>
      <div class="row-b">${t.page ? `<a class="b" href="${t.page}">Open the whole page</a>` : ""}${t.stop ? `<button class="b">${t.stop}</button>` : ""}</div>
      <div class="sec"><header><h2>As a command</h2><button class="cp" data-copy="hallkeep ${cmdFor(t)} show ${t.id}">Copy</button></header><pre class="adr" style="margin:0;white-space:pre-wrap;font-size:15px;line-height:1.5">hallkeep ${cmdFor(t)} show ${t.id}</pre></div></div>`;
    $(".from span", leaf).textContent = line;
    leaves.append(leaf);
    from.push(btn);
    $("h1", leaf).focus({ preventScroll: true });
    if (innerWidth <= 860) scrollTo(0, 0);
  }
  function close() {
    const last = $(".leaves > .pushed:last-child");
    if (!last) return false;
    last.remove();
    const b = from.pop();
    b?.setAttribute("aria-expanded", "false");
    if (!$(".leaves > .pushed")) { const a = $$(".aside"); a.forEach((x) => { x.hidden = false; x.classList.remove("aside"); leaves.append(x); }); }
    b?.focus();
    return true;
  }

  // Yes and no. The answer becomes part of the record, and can be taken back.
  const said = { yes: "You said yes.", no: "You said no." };
  function answer(li, which) {
    const was = li.innerHTML, wasClass = li.className;
    const sentence = li.dataset.said;
    li.className = "answered";
    li.innerHTML = `<p class="say"><b>${said[which]}</b> ${li.dataset[which]} <button class="t">Undo</button></p>`;
    head();
    const u = $("button", li);
    u.focus();
    u.onclick = () => { li.innerHTML = was; li.className = wasClass; li.dataset.said = sentence; head(); $(".b", li)?.focus(); };
  }
  function head() {
    const h = $("[data-count]");
    if (!h) return;
    const c = $$(".asks > li:not(.answered)").length;
    h.textContent = c ? `${["", "One thing waits", "Two things wait", "Three things wait"][c]} for your yes` : "Nothing waits for you";
  }

  function plan(yes) {
    $$("[data-plan='yes']").map((b) => b.closest(".slab")).forEach((s) => {
      s.classList.remove("pink");
      s.style.cssText = "background:var(--sheet-2);border-radius:18px";
      s.innerHTML = `<h2 tabindex="-1">${yes ? "All 4 changes are made" : "You refused the plan"}</h2><p>${yes ? "Done at 14:09. ops-agent has been told. Each can be undone from Home." : "Nothing was changed. ops-agent has been told."}</p><div class="row-b"><a class="b" href="home.html">Back to Home</a></div>`;
      if (s.offsetParent) s.firstChild.focus();
    });
    const h = $(".leaf:last-child h1"); if (h) h.textContent = yes ? "4 changes, all made" : "4 changes, refused";
  }

  document.addEventListener("click", (e) => {
    const pl = e.target.closest("[data-plan]"); if (pl) return plan(pl.dataset.plan === "yes");
    const o = e.target.closest("[data-open]"); if (o) return open(o.dataset.open, o);
    if (e.target.closest("[data-close]")) return close();
    const a = e.target.closest("[data-answer]"); if (a) return answer(a.closest("li"), a.dataset.answer);
    const d = e.target.closest("[data-mark]"); if (d) { const li = d.closest("li"); d.textContent = "Done, thank you"; d.disabled = true; li.style.opacity = 1; return; }
    const c = e.target.closest("[data-copy]");
    if (c) {
      navigator.clipboard?.writeText(c.dataset.copy).catch(() => {});
      const t = c.dataset.label ||= c.textContent; c.textContent = "Copied"; c.classList.add("did");
      setTimeout(() => { c.textContent = t; c.classList.remove("did"); }, 1400);
      return;
    }
    $$("details.as[open], .nav details[open]").forEach((x) => x.contains(e.target) || (x.open = false));
  });
  $$(".pick input").forEach((r) => r.addEventListener("change", () => $$(".done li").forEach((li) => (li.hidden = r.value !== "all" && li.dataset.by !== r.value))));

  // The line: find a thing by its name, or say what you want done. It reads back what it
  // understood and shows the change first; it never acts on Enter alone.
  const input = $("#line"), list = $("#found");
  if (!input) return;
  const agents = !document.body.hasAttribute("data-no-agent");
  const member = document.body.hasAttribute("data-member");
  const jobs = [
    { t: "Add an app", w: "add app connect new", href: "add-app.html" },
    { t: "Add a person", w: "add person invite new", href: "#" },
    { t: "Someone is leaving", w: "leaving leave offboard remove end", href: "people.html" },
    { t: "Why could someone not sign in?", w: "why failed cannot sign in", href: "app-mismatch.html" },
  ];
  const here = JSON.parse(document.body.dataset.here || "[]");
  let opts = [], at = 0;
  const esc = (s) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
  const match = (q, kinds) => Object.entries(things).filter(([k, t]) => kinds.includes(t.kind) && k !== "riverside" && k !== "lab" &&
    q.split(" ").some((w) => w.length > 2 && !["the", "access", "people", "with", "sign", "from", "for", "and", "set", "app"].includes(w) && t.name.toLowerCase().replace(".toml", "").split(/[ -]/).some((p) => p.startsWith(w))));
  function look(raw) {
    const q = raw.toLowerCase().trim(), out = [];
    if (member) {
      const apps = $$(".mine a").map((a) => ({ g: "Your apps", k: "app", t: $("strong", a).textContent, kind: "Open", href: a.getAttribute("href") }));
      return apps.filter((a) => !q || a.t.toLowerCase().includes(q));
    }
    if (!q) {
      here.forEach(([t, href]) => out.push({ g: "On this page", k: "job", t, href }));
      jobs.forEach((j) => out.push({ g: "Often wanted", k: "job", t: j.t, href: j.href }));
      return out;
    }
    const who = match(q, ["person", "group"]), what = match(q, ["app"]), other = match(q, ["agent", "file"]);
    const give = /\b(give|let|add|allow|can)\b/.test(q), end = /\b(leav|left|offboard|remove|end|fire)/.test(q), why = /\bwhy|can'?t|cannot|fail/.test(q);
    if (why && (who[0] || what[0])) out.push({ g: "Understood as", k: "job", t: `Explain ${who[0] ? who[0][1].name + "'s last sign-in" : "the failed sign-ins"}${what[0] ? " to " + what[0][1].name : ""}`, d: "Shows what was sent, what came back and where it stopped.", href: "app-mismatch.html" });
    else if (end && who[0]?.[1].kind === "person") out.push({ g: "Understood as", k: "job", t: `End ${who[0][1].name}'s membership`, d: "First shows what would end. Nothing happens before you confirm.", href: "offboard.html" });
    else if (give && who[0] && what[0]) out.push({ g: "Understood as", k: "job", t: `Give ${who[0][1].name} access to ${what[0][1].name}`, d: "First shows what would change. Nothing happens before you confirm.", href: "app.html" });
    const verb = out.length > 0, one = who[0]?.[1];
    [...who, ...what, ...other].forEach(([, t]) => out.push({ g: "Called that", k: t.kind, t: t.name, kind: { person: "Person", group: "Group", app: "App", agent: "Agent", file: "File" }[t.kind], href: t.page || "#", key: Object.keys(things).find((k) => things[k] === t) }));
    if (!verb && one?.kind === "person") {
      const first = one.name.split(" ")[0];
      out.push({ g: `With ${one.name}`, k: "job", t: `Let ${first} use an app`, href: "#" }, { g: `With ${one.name}`, k: "job", t: `${first} is leaving`, href: "offboard.html" }, { g: `With ${one.name}`, k: "job", t: `Why could ${first} not sign in?`, href: "app-mismatch.html" });
    }
    if (!out.length) jobs.filter((j) => q.split(" ").some((w) => w.length > 2 && j.w.includes(w))).forEach((j) => out.push({ g: "Hallkeep can do this", k: "job", t: j.t, href: j.href }));
    if (agents && q.includes(" ")) out.push({ g: "Or hand it over", k: "agent", t: "Ask ops-agent to work it out", d: "It answers with a plan. Nothing changes before your yes.", href: "plan.html" });
    return out;
  }
  function draw() {
    opts = look(input.value); at = 0;
    let g = "";
    list.innerHTML = opts.map((o, i) => `${o.g !== g ? `<h3 role="presentation">${(g = o.g)}</h3>` : ""}<div class="opt" role="option" id="o${i}" aria-selected="${i === 0}" data-i="${i}">${svg(o.k)}<strong>${esc(o.t)}</strong><span class="kind">${o.kind || ""}</span>${o.d ? `<span class="what">${o.d}</span>` : ""}</div>`).join("")
      || `<p class="none">Nothing here is called that. Try a name, or say it like “give Priya access to Grafana”.</p>`;
    list.hidden = false;
    input.setAttribute("aria-expanded", "true");
    input.setAttribute("aria-activedescendant", opts.length ? "o0" : "");
  }
  function move(by) { if (!opts.length) return; at = (at + by + opts.length) % opts.length; $$(".opt", list).forEach((o, i) => o.setAttribute("aria-selected", i === at)); input.setAttribute("aria-activedescendant", "o" + at); $("#o" + at).scrollIntoView({ block: "nearest" }); }
  function hide() { list.hidden = true; input.setAttribute("aria-expanded", "false"); }
  function go(i) { const o = opts[i]; if (o?.href && o.href !== "#") location.href = o.href + location.search; else hide(); }
  input.addEventListener("focus", draw);
  input.addEventListener("input", draw);
  input.addEventListener("blur", () => setTimeout(hide, 120));
  input.addEventListener("keydown", (e) => {
    if (e.key === "ArrowDown") { e.preventDefault(); list.hidden ? draw() : move(1); }
    else if (e.key === "ArrowUp") { e.preventDefault(); move(-1); }
    else if (e.key === "Enter" && !list.hidden) { e.preventDefault(); go(at); }
    else if (e.key === "Escape") { e.stopPropagation(); hide(); input.value = ""; input.blur(); }
  });
  list.addEventListener("mousedown", (e) => { e.preventDefault(); const o = e.target.closest(".opt"); if (o) go(+o.dataset.i); });
  document.addEventListener("keydown", (e) => {
    if (e.key === "/" && !e.target.closest("input, textarea")) { e.preventDefault(); input.focus(); }
    if (e.key === "Escape") { const d = $("details.as[open], .nav details[open]"); if (d) { d.open = false; $("summary", d).focus(); } else close(); }
  });

  // Ways in for a link or a picture: #line=words, #open=name, #advanced, #as
  const h = decodeURIComponent(location.hash.slice(1));
  if (h.startsWith("line")) { input.value = h.slice(5); input.focus(); draw(); }
  if (h.startsWith("open=")) { const b = $(`.leaf [data-open="${h.slice(5)}"]`); if (b) open(h.slice(5), b); }
  if (h === "advanced") $(".adv").open = true;
  if (h === "as") $("details.as").open = true;
})();
