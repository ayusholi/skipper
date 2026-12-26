// Mockup. `S` has the shape GET /panel/state will return; send() will POST typed commands.
const S = {
  up: "Brain connected, up 1 day 19 h",
  doing: "Standing post beside your editor",
  why: "You started a focus session at 14:02.",
  tasks: [
    { id: 1, text: "Finish the project report", main: true, note: "In hand, due today" },
    { id: 2, text: "Reply to the course office" },
    { id: 3, text: "Pay the internet bill", note: "Due Friday" },
    { id: 4, text: "Book the dentist", done: true },
  ],
  hours: [[8, 12], [9, 48], [10, 55], [11, 31], [12, 9], [13, 42], [14, 27]],
  apps: [["VS Code", 118], ["Brave", 71], ["Terminal", 22]],
  dials: [
    { name: "Sass", at: 2, words: ["Plain", "Dry", "Sharp", "Commander"] },
    { name: "Talk", at: 1, words: ["Rarely", "Some", "Often", "A lot"] },
    { name: "Activity", at: 1, words: ["Still", "Calm", "Lively", "Restless"] },
  ],
  mood: { Energy: .62, Irritation: .18, Pride: .44, Concern: .12 },
  focusEnds: Date.now() + 27 * 60e3 + 14e3,
  log: [
    ["14:02", "Took post beside your editor", "You started a focus session."],
    ["13:48", "Held a break nudge", "You were in the middle of typing."],
    ["13:20", "Asked about closing Firefox", "Unused for 40 minutes, holding 900 MB. You said no."],
    ["12:31", "Told you where you left off", "You were away for 22 minutes."],
    ["11:05", "Looked proud", "You finished \u201cBook the dentist\u201d."],
  ],
};
const $ = (id) => document.getElementById(id);
const el = (tag, text, cls) => Object.assign(document.createElement(tag), { textContent: text ?? "", className: cls ?? "" });
const span = (m) => (m >= 60 ? `${Math.floor(m / 60)} h ${m % 60} min` : `${m} min`);
const now = () => new Date().toTimeString().slice(0, 5);

function tasks() {
  $("tasks").replaceChildren(...S.tasks.map((t) => {
    const li = el("li", "", `${t.main ? "main" : ""} ${t.done ? "done" : ""}`), label = el("label"), box = el("input"), text = el("span", t.text);
    box.type = "checkbox"; box.checked = !!t.done;
    box.onchange = () => { t.done = box.checked; if (t.done) did(`Marked \u201c${t.text}\u201d done`, "You ticked it on the panel."); tasks(); };
    if (t.note && !t.done) text.append(el("small", t.note));
    label.append(box, text); li.append(label); return li;
  }));
}
function tape() {
  $("tape").replaceChildren(...S.log.map(([at, what, why]) => { const li = el("li"); li.append(el("span", at), el("b", what), el("small", why)); return li; }));
}
let rest;
function did(what, why) {
  S.log.unshift([now(), what, why]); tape(); $("tape").scrollTop = 0;
  document.body.classList.add("busy"); clearTimeout(rest); rest = setTimeout(() => document.body.classList.remove("busy"), 2400);
}
function day() {
  const total = S.hours.reduce((n, [, m]) => n + m, 0), tip = $("tip");
  $("total").textContent = `${span(total)} at the screen`;
  $("chart").replaceChildren(...S.hours.map(([h, m]) => {
    const b = el("button"), bar = el("i"), words = `${h}:00 to ${h + 1}:00, ${m} min`;
    bar.style.height = `${(m / 60) * 100}%`; b.setAttribute("aria-label", words); b.append(bar);
    const show = () => { const r = b.getBoundingClientRect(); tip.textContent = words; tip.style.cssText = `opacity:1;left:${r.left - 40}px;top:${r.bottom - r.height * m / 60 - 38}px`; };
    b.onpointerenter = b.onfocus = show; b.onpointerleave = b.onblur = () => (tip.style.opacity = 0);
    return b;
  }));
  const hours = el("div", "", "hours"); hours.append(el("span", `${S.hours[0][0]}:00`), el("span", "Now"));
  $("chart").after(hours);
  $("apps").replaceChildren(...S.apps.flatMap(([app, m]) => [el("dt", app), el("dd", span(m))]));
}
function dials() {
  $("dials").replaceChildren(...S.dials.map((d) => {
    const box = el("label", "", "dial"), knob = el("i", "", "knob"), range = el("input"), word = el("span");
    Object.assign(range, { type: "range", min: 0, max: 3, step: 1, value: d.at });
    const set = () => { knob.style.setProperty("--at", d.at / 3); word.textContent = d.words[d.at]; range.setAttribute("aria-valuetext", d.words[d.at]); };
    range.oninput = () => { d.at = +range.value; set(); };
    range.onchange = () => did(`Set ${d.name.toLowerCase()} to ${d.words[d.at].toLowerCase()}`, "You turned the dial.");
    set(); box.append(knob, el("b", d.name), word, range); return box;
  }));
}
function mood() {
  $("mood").innerHTML = Object.entries(S.mood).map(([name, v]) => `<div class="meter" role="img" aria-label="${name} ${Math.round(v * 100)} of 100">
    <svg viewBox="0 0 104 56"><path d="M6 54V48A46 44 0 0 1 98 48V54Z" fill="var(--paper)" stroke="var(--ink)" stroke-width="3"/>
    ${[0, .25, .5, .75, 1].map((t) => `<path d="M52 15V21" stroke="var(--ink-soft)" stroke-width="2" transform="rotate(${-62 + t * 124} 52 54)"/>`).join("")}
    <path d="M52 54V20" stroke="var(--crew)" stroke-width="3" stroke-linecap="round" transform="rotate(${-62 + v * 124} 52 54)"/><circle cx="52" cy="53" r="5" fill="var(--ink)"/></svg>${name}</div>`).join("");
}
function tick() {
  $("clock").textContent = now();
  const left = Math.max(0, Math.round((S.focusEnds - Date.now()) / 1000)), on = left > 0;
  $("left").textContent = on ? `${String(Math.floor(left / 60)).padStart(2, "0")}:${String(left % 60).padStart(2, "0")}` : "--:--";
  $("go").textContent = on ? "Stop" : "Start"; $("mins").parentElement.hidden = on;
  $("doing").textContent = S.doing; $("why").textContent = S.why;
}
$("go").onclick = () => {
  const on = S.focusEnds > Date.now(), m = Math.min(180, Math.max(5, +$("mins").value || 45));
  S.focusEnds = on ? 0 : Date.now() + m * 60e3;
  S.doing = on ? "Back in his corner" : "Standing post beside your editor";
  S.why = on ? "You stopped the focus session." : `You started ${m} minutes of focus.`;
  did(on ? "Left his post" : "Took post beside your editor", S.why); tick();
};
$("quiet").onchange = (e) => {
  S.doing = e.target.checked ? "Standing down" : "Back on duty"; S.why = "You flipped the switch.";
  did(S.doing, S.why); tick();
};
$("add").onsubmit = (e) => { e.preventDefault(); const box = e.target.elements[0], text = box.value.trim(); if (!text) return; S.tasks.push({ id: Date.now(), text }); box.value = ""; tasks(); did(`Added \u201c${text}\u201d`, "You typed it on the panel."); };
$("say").onsubmit = (e) => { e.preventDefault(); const text = $("words").value.trim(); if (!text) return; $("words").value = ""; did(`Heard \u201c${text}\u201d`, "The real panel will hand this to him, as if typed in his box."); };
$("link").textContent = S.up;
tasks(); tape(); day(); dials(); mood(); tick(); setInterval(tick, 1000);
