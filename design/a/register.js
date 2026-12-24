// Theme, remembered from index.html.
try { const t = localStorage.getItem("hk-theme"); if (t) document.documentElement.dataset.theme = t; } catch {}

addEventListener("DOMContentLoaded", () => {
  const $ = (s, r = document) => r.querySelector(s), $$ = (s, r = document) => [...r.querySelectorAll(s)];
  let entry = 4822;
  const next = () => (++entry).toLocaleString("en-US");

  $$("[data-theme-set]").forEach((b) => b.onclick = () => {
    const t = b.dataset.themeSet;
    if (t) document.documentElement.dataset.theme = t; else delete document.documentElement.dataset.theme;
    try { t ? localStorage.setItem("hk-theme", t) : localStorage.removeItem("hk-theme"); } catch {}
  });

  // An answer replaces the buttons with a sentence and puts the name on the rule.
  $$("[data-say]").forEach((b) => b.onclick = () => {
    const line = b.closest(".line"), n = next();
    $(".row", line).outerHTML = `<p role="status" tabindex="-1"><strong>${b.dataset.say}</strong></p>`;
    const name = $(".signature", line); if (name) name.innerHTML = `<b>Ines Falk</b><span>10:02, entry ${n}</span>`;
    line.classList.add("answered"); line.classList.remove("open");
    $("[role=status]", line).focus();
    const open = $$(".open [data-say]").length, h = $("[data-count]");
    if (h) h.textContent = open ? "One request needs your yes" : "Nothing needs your yes";
    $$("[data-hide-when-answered]").forEach((e) => e.hidden = true);
  });

  $$("[data-copy]").forEach((b) => b.onclick = async () => {
    const was = b.textContent;
    try { await navigator.clipboard.writeText(b.dataset.copy); b.textContent = "Copied"; } catch { b.textContent = "Select it"; }
    setTimeout(() => b.textContent = was, 1600);
  });

  const find = $("[data-find]");
  if (find) find.oninput = () => {
    const q = find.value.trim().toLowerCase(); let n = 0;
    $$(find.dataset.find).forEach((r) => { r.hidden = !r.textContent.toLowerCase().includes(q); n += !r.hidden; });
    const none = $("[data-none]"); if (none) none.hidden = n > 0;
  };

  $$("[data-by]").forEach((r) => r.onchange = () =>
    $$(".log[data-hand]").forEach((l) => l.hidden = r.value !== "all" && l.dataset.hand !== r.value));

  const must = $("[data-must]");
  if (must) must.onchange = () => $("#" + must.dataset.must).disabled = !must.checked;

  // Add an app: the sentence at the foot is written as the fields are filled.
  const form = $("#add");
  if (form) {
    const write = () => {
      const app = form.app.value, at = form.at.value.trim(), who = $$("[name=who]:checked", form);
      const people = who.reduce((s, c) => s + +c.dataset.n, 0), blank = '<span class="blank"></span><span class="vh">not filled in yet</span>';
      const names = who.map((c) => `<b>${c.value}</b>`), b = document.createElement("b"); b.textContent = at;
      $("#picking").hidden = !!app; $("#picked").hidden = !app;
      $$("[data-app]").forEach((e) => e.textContent = app || "the app");
      $$("[data-rest]").forEach((e) => e.hidden = !app); $$("[data-first]").forEach((e) => e.hidden = !!app);
      $("#sentence").innerHTML = `${app ? `<b>${app}</b>` : blank} at ${at ? b.outerHTML : blank} is open to ${names.length ? names.join(" and ") + `: ${people} people` : blank}.`;
      $("#write").disabled = !(app && at && who.length); $("#write").textContent = app ? `Add ${app}` : "Add the app";
    };
    form.oninput = write;
    form.onsubmit = (e) => { e.preventDefault(); location.href = "add-app-values.html"; };
    $("#again").onclick = () => { form.app.forEach((r) => r.checked = false); write(); $("#find").focus(); };
    if (location.hash === "#filled") {
      form.app.value = "Grafana"; form.at.value = "grafana.northwind.example";
      $$("[name=who]", form).slice(0, 2).forEach((c) => c.checked = true);
    }
    write();
  }
  if (location.hash === "#advanced") { const d = $("#advanced"); d.open = true; d.scrollIntoView(); }
  if (location.hash === "#another-way") $("#another-way").open = true;
});
