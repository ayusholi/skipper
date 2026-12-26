"use strict";
// Shows GET /panel/state and sends what's pressed to POST /panel/do. No other addresses.
const EVERY = 2000, REPLY_LASTS = 7000;
const DIALS = [
  ["sass", "Sass", ["Plain", "Dry", "Sharp", "Commander"]],
  ["talk", "Talk", ["Rarely", "Some", "Often", "A lot"]],
  ["activity", "Activity", ["Still", "Calm", "Lively", "Restless"]],
];
const MOODS = ["Energy", "Irritation", "Pride", "Concern"];
const $ = (id) => document.getElementById(id);
const el = (tag, text, cls) => Object.assign(document.createElement(tag), { textContent: text ?? "", className: cls ?? "" });
const span = (m) => (m >= 60 ? `${Math.floor(m / 60)} h ${m % 60} min` : `${m} min`);
const plural = (n, word) => `${n} ${word}${n === 1 ? "" : "s"}`;

// ---- drawing: each part is only redrawn when its own data has changed ----

const seen = {};
function changed(part, data) {
  const now = JSON.stringify(data), was = seen[part];
  seen[part] = now;
  return was !== now;
}

function tasks(open, done) {
  const row = (t, isDone, main) => {
    const li = el("li", "", `${main ? "main" : ""} ${isDone ? "done" : ""}`), label = el("label"), box = el("input"), text = el("span", t.text);
    box.type = "checkbox"; box.checked = isDone;
    box.onchange = () => send(isDone ? { reopen: t.id } : { done: t.id });
    if (t.note) text.append(el("small", t.note));
    label.append(box, text); li.append(label);
    return li;
  };
  const rows = [...open.map((t, i) => row(t, false, i === 0)), ...done.map((t) => row(t, true, false))];
  $("tasks").replaceChildren(...rows);
  if (!rows.length) $("tasks").append(el("p", "Nothing planned yet. Add the main thing first."));
}

function day(him) {
  const tip = $("tip");
  $("total").textContent = him.tracking ? `${span(him.minutes)} at the screen` : "Screen time is off";
  $("chart").replaceChildren(...him.hours.map(([from, m]) => {
    const b = el("button"), bar = el("i"), words = `Hour from ${from}, ${m} min`;
    b.type = "button"; bar.style.height = `${(m / 60) * 100}%`; b.setAttribute("aria-label", words); b.append(bar);
    b.onpointerenter = b.onfocus = () => {
      const r = b.getBoundingClientRect();
      tip.textContent = words; tip.style.left = `${r.left - 40}px`; tip.style.top = `${r.bottom - (r.height * m) / 60 - 38}px`; tip.style.opacity = 1;
    };
    b.onpointerleave = b.onblur = () => (tip.style.opacity = 0);
    return b;
  }));
  $("hours").replaceChildren(...(him.hours.length ? [el("span", him.hours[0][0]), el("span", "Now")] : []));
  $("apps").replaceChildren(...him.apps.flatMap(([app, m]) => [el("dt", app), el("dd", span(m))]));
  if (!him.tracking) $("apps").append(el("dt", "Set track_apps = true in brain.toml."));
}

function dial([key, name, words]) {
  const box = el("label", "", "dial"), knob = el("i", "", "knob"), range = el("input"), word = el("span");
  Object.assign(range, { type: "range", min: 0, max: 3, step: 1 });
  const show = () => {
    knob.style.setProperty("--at", range.value / 3);
    word.textContent = words[range.value]; range.setAttribute("aria-valuetext", words[range.value]);
  };
  range.oninput = show;
  range.onchange = () => send({ say: `${key} ${range.value}` });
  box.append(knob, el("b", name), word, range); $("dials").append(box);
  return (level) => { range.value = level; show(); };
}

function mood(levels) {
  // Numbers and fixed names only, so this is safe as HTML.
  $("mood").innerHTML = levels.map((level, i) => {
    const v = Math.min(1, Math.max(0, Number(level) || 0));
    const ticks = [0, 0.25, 0.5, 0.75, 1].map((t) => `<path d="M52 15V21" stroke="var(--ink-soft)" stroke-width="2" transform="rotate(${-62 + t * 124} 52 54)"/>`).join("");
    return `<div class="meter" role="img" aria-label="${MOODS[i]} ${Math.round(v * 100)} of 100"><svg viewBox="0 0 104 56">
      <path d="M6 54V48A46 44 0 0 1 98 48V54Z" fill="var(--paper)" stroke="var(--ink)" stroke-width="3"/>${ticks}
      <path d="M52 54V20" stroke="var(--crew)" stroke-width="3" stroke-linecap="round" transform="rotate(${-62 + v * 124} 52 54)"/>
      <circle cx="52" cy="53" r="5" fill="var(--ink)"/></svg>${MOODS[i]}</div>`;
  }).join("");
}

function tape(log) {
  $("tape").replaceChildren(...log.map(([at, what, why]) => { const li = el("li"); li.append(el("span", at), el("b", what), el("small", why)); return li; }));
  if (!log.length) $("tape").append(el("p", "Nothing yet today."));
}

let focusEnds = 0;
function second() {
  $("clock").textContent = new Date().toTimeString().slice(0, 5);
  const left = Math.max(0, Math.round((focusEnds - Date.now()) / 1000)), on = left > 0;
  $("left").textContent = on ? `${String(Math.floor(left / 60)).padStart(2, "0")}:${String(left % 60).padStart(2, "0")}` : "--:--";
  $("go").textContent = on ? "Stop" : "Start"; $("mins").parentElement.hidden = on;
}

const turn = Object.fromEntries(DIALS.map((d) => [d[0], dial(d)]));
let pressing = 0, heard;
function show({ up_seconds, him }) {
  const h = Math.floor(up_seconds / 3600), days = Math.floor(h / 24);
  const up = h < 1 ? "under an hour" : days ? `${plural(days, "day")} ${h % 24} h` : `${h} h`;
  link(him.connected, him.connected ? `Skipper is here, brain up ${up}` : `The robot isn't running, brain up ${up}`);
  // On the crew page that screen shows whoever is picked.
  if (page !== "crew") { $("doing").textContent = him.doing; $("why").textContent = him.why; }
  document.body.classList.toggle("busy", him.busy || pressing > 0);
  if (changed("tasks", [him.tasks, him.done])) tasks(him.tasks, him.done);
  if (changed("day", [him.tracking, him.hours, him.minutes, him.apps])) day(him);
  if (changed("mood", him.mood)) mood(him.mood);
  if (changed("log", him.log)) tape(him.log);
  for (const [key] of DIALS) if (changed(key, him[key])) turn[key](him[key]);
  $("quiet").checked = him.quiet; $("quiet").disabled = !him.connected;
  $("calls").textContent = him.calls ? `Fresh lines today: ${him.calls[0]} of ${him.calls[1]}.` : "He uses stock lines. For fresh ones, set enabled = true under [llm] in brain.toml.";
  // What he took a moment to say. The first look only finds out where he'd got to.
  if (heard !== undefined && heard !== him.said[0]) reply(him.said[1]);
  heard = him.said[0];
  if (him.doing === "Thinking") setTimeout(look, 600);
  focusEnds = him.focus ? Date.now() + him.focus.seconds_left * 1000 : 0;
  second();
}
function link(on, words) { $("lamp").classList.toggle("on", on); $("link").textContent = words; }

// ---- his memory ----

let page = "today", editing = false;
function open(name) {
  page = name; editing = false; delete seen.memory; delete seen.member;
  document.body.classList.toggle("on-jobs", ["jobs", "crew", "guide"].includes(name));
  if (name !== "crew") { $("face").className = ""; $("face").style.backgroundPosition = ""; }
  for (const part of document.querySelectorAll("[data-page]")) part.hidden = part.dataset.page !== name;
  for (const key of document.querySelectorAll("[data-open]")) {
    const on = key.dataset.open === name;
    key.classList.toggle("lit", on); on ? key.setAttribute("aria-current", "page") : key.removeAttribute("aria-current");
  }
  if (name === "guide") guide();
  look();
}
for (const key of document.querySelectorAll("[data-open]")) key.onclick = () => { whose = ""; open(key.dataset.open); };

function press(words, label, act) {
  const b = el("button", words); b.type = "button"; b.setAttribute("aria-label", label); b.onclick = () => act(b);
  return b;
}
/** Deleting can't be undone, so it takes a second press. */
function remover(text, wish, word = "Delete", sure = "Delete for good") {
  return press(word, `${word}: ${text}`, (b) => {
    if (b.classList.contains("sure")) return send(wish);
    b.textContent = sure; b.classList.add("sure");
    b.onblur = () => { b.textContent = word; b.classList.remove("sure"); };
  });
}
function note(m) {
  const li = el("li"), text = el("span", m.text), row = el("div");
  row.append(el("small", { you: "About you", project: "Project" }[m.kind]), press("Edit", `Edit: ${m.text}`, () => {
    editing = true;
    const box = el("textarea"); box.value = m.text; box.rows = 3; box.maxLength = 300; box.setAttribute("aria-label", "Change this memory");
    const stop = () => { editing = false; delete seen.memory; look(); };
    box.onkeydown = async (e) => {
      if (e.key === "Escape") stop();
      if (e.key !== "Enter") return;
      e.preventDefault();
      if (!box.value.trim() || (await send({ edit: { id: m.id, text: box.value } }))) stop();
    };
    li.replaceChildren(box, el("small", "Enter saves it, Esc leaves it as it was.")); box.focus();
  }), remover(m.text, { forget: m.id }));
  if (!row.firstChild.textContent) row.firstChild.remove();
  li.append(text, row);
  return li;
}
const GROWN = ["", "A sprout", "Small", "Tall", "In flower"], DAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
function painted([sunday, week]) {
  const li = el("li"), bars = el("div", "", "week"), most = Math.max(...week), total = week.reduce((a, b) => a + b, 0);
  const until = new Date(`${sunday}T12:00`).toLocaleDateString("en-GB", { day: "numeric", month: "long" });
  week.forEach((m, i) => { const bar = el("i"); bar.style.height = `${Math.max((m / most) * 100, 2)}%`; bar.title = `${DAYS[i]}, ${span(m)}`; bars.append(bar); });
  bars.setAttribute("role", "img"); bars.setAttribute("aria-label", week.map((m, i) => `${DAYS[i]} ${span(m)}`).join(", "));
  li.append(bars, el("small", `Week to ${until}, ${span(total)} of focus`));
  return li;
}
function plant([month, size]) {
  const li = el("li"), svg = (tag) => document.createElementNS("http://www.w3.org/2000/svg", tag), box = svg("svg"), use = svg("use");
  use.setAttribute("href", `#p${size}`); box.setAttribute("aria-hidden", "true"); box.append(use);
  li.append(box, el("span", month), el("small", GROWN[size]));
  return li;
}
function memory({ facts, views, diary, kept, plants, paintings }) {
  const fill = (id, rows, none) => $(id).replaceChildren(...(rows.length ? rows : [el("p", none)]));
  fill("facts", facts.map(note), $("find").value.trim() ? "Nothing matches that." : "Nothing yet. Tell him something worth keeping.");
  fill("views", views.map(note), "None yet. He forms them as the days go by.");
  fill("diary", diary.map(([day, text, score]) => {
    const li = el("li"), date = new Date(`${day}T12:00`).toLocaleDateString("en-GB", { weekday: "long", day: "numeric", month: "long" }), row = el("div");
    row.append(el("small", score ? `${date}, ${score} of 10` : date), remover(`diary for ${date}`, { forget_day: day })); li.append(el("span", text), row);
    return li;
  }), "The first entry comes this evening.");
  fill("crate", kept.map((k) => {
    const li = el("li"), row = el("div"); row.append(remover(k.text, { uncrate: k.id })); li.append(el("span", k.text), row);
    return li;
  }), "Empty. Tell him: keep, then a link or a note.");
  fill("weeks", paintings.map(painted), "He paints the first one on Sunday evening.");
  fill("plants", plants.map(plant), "One hour of focus this month brings up the first.");
}
async function recall() {
  const find = $("find").value, got = await fetch(`/panel/memory?find=${encodeURIComponent(find)}`);
  if (!got.ok) throw new Error(got.status);
  const all = await got.json();
  // Not under someone's hands, and not for a search already changed.
  if (!editing && find === $("find").value && changed("memory", [all, find])) memory(all);
}
$("find").oninput = () => look();

// ---- jobs ----

let whose = "";
let job = Number((location.hash.match(/^#job-(\d+)$/) || [])[1]) || 0;
const STATES = { waiting: "In line", working: "On it", done: "Done", ready: "Waits for your yes", kept: "Kept as a branch", dropped: "Thrown away", failed: "Failed", stopped: "Stopped" };
const KINDS = {
  research: { hint: "What to find out", say: (what) => `research ${what}` },
  catch_up: { hint: "", say: (_, repo) => `catch me up on ${repo}` },
  fix: { hint: "What to fix", say: (what, repo) => `fix ${what} in ${repo}` },
};
const titled = (j) => ({ research: j.what.charAt(0).toUpperCase() + j.what.slice(1), catch_up: `Catch up on ${j.repo}`, fix: `Fix ${j.what} in ${j.repo}` })[j.kind];
function facts(j) {
  const ran = j.started && j.ended ? j.ended - j.started : 0, parts = [STATES[j.state]];
  if (j.started && j.worker !== "Skipper") parts.unshift(j.worker);
  if (ran) parts.push(ran < 90 ? plural(ran, "second") : span(Math.round(ran / 60)));
  if (j.dollars != null) parts.push(j.dollars < 0.01 ? "under a cent" : `$${j.dollars.toFixed(2)}`);
  // Stopped before it said what it cost: the limits count all it might have.
  else if (j.ended && j.counted) parts.push(`counted as ${dollars(j.counted)}`);
  return parts.join(", ");
}
const dollars = (n) => `$${n.toFixed(Number.isInteger(n) ? 0 : 2)}`;
/** Text with its web addresses as links. Never as HTML: a model wrote it. */
function linked(text) {
  const p = el("p", "", "words");
  for (const [i, part] of text.split(/(https?:\/\/[^\s<>()\[\]"]*[^\s<>()\[\]".,;:!?])/).entries()) {
    if (i % 2) p.append(Object.assign(el("a", part), { href: part, target: "_blank", rel: "noreferrer noopener" }));
    else p.append(part);
  }
  return p;
}
function patch(diff) {
  const pre = el("pre");
  for (const line of diff.split("\n")) {
    const tag = /^\+(?!\+\+ )/.test(line) ? "ins" : /^-(?!-- )/.test(line) ? "del" : "span";
    pre.append(el(tag, `${line}\n`));
  }
  return pre;
}
function jobPage({ on, repos, jobs, waits, open: shown }) {
  const waiting = new Map(waits);
  $("jobs-title").textContent = whose ? `${whose}'s jobs` : "Jobs for him"; $("all-jobs").hidden = !whose;
  if (changed("repos", [on, repos])) {
    const was = $("repo").value;
    $("repo").replaceChildren(...repos.map((r) => el("option", r)));
    if (repos.includes(was)) $("repo").value = was;
    $("give").hidden = !on; $("jobs-off").hidden = on;
  }
  if (changed("jobs", [jobs, waits, job])) {
    $("jobs").replaceChildren(...jobs.map((j) => {
      const li = el("li"), b = press(titled(j), `Job ${j.id}: ${titled(j)}, ${STATES[j.state]}`, () => { job = j.id; look(); });
      b.append(el("small", waiting.get(j.id) || facts(j))); if (j.id === job) b.setAttribute("aria-current", "true"); li.append(b);
      return li;
    }));
    if (!jobs.length) $("jobs").append(el("p", on ? "None yet. Start one below, and he brings you the result." : ""));
  }
  const { steps, report, diff, ...j } = shown || {};
  if (changed("job", [j, waiting.get(j.id)])) {
    $("job-head").replaceChildren(el("h2", shown ? titled(j) : "Pick a job to read it"));
    if (shown) {
      const row = el("div"), name = `job ${j.id}`;
      if (j.state === "ready") {
        const yes = press("Keep as a branch", `Keep the change of ${name} as a branch`, () => send({ keep_job: j.id })); yes.className = "yes";
        row.append(yes, remover(name, { drop_job: j.id }, "Throw it away", "Throw it away for good"));
      }
      if (j.state === "waiting" || j.state === "working") row.append(press("Stop", `Stop ${name}`, () => send({ say: `stop job ${j.id}` })));
      else if (j.state !== "ready") row.append(remover(name, { delete_job: j.id }));
      $("job-head").append(el("p", [facts(j), waiting.get(j.id)].filter(Boolean).join(". ")), row);
    }
  }
  if (changed("job-body", [steps, report, diff])) {
    const body = [];
    if (report) body.push(linked(report));
    if (diff) body.push(el("h3", "The change. He hasn't run or tested it."), patch(diff));
    if (steps?.length) {
      const list = el("ol");
      list.append(...steps.map(([at, text]) => { const li = el("li"); li.append(el("small", at), el("span", text)); return li; }));
      body.push(el("h3", "What he did"), list);
    }
    $("job-body").replaceChildren(...body);
  }
}
async function roster() {
  const asked = job, of = whose, got = await fetch(`/panel/jobs?of=${encodeURIComponent(of)}${asked ? `&open=${asked}` : ""}`);
  if (!got.ok) throw new Error(got.status);
  const all = await got.json();
  if (asked !== job || of !== whose) return;
  // Nothing picked, or it is gone: the latest.
  if (!all.open && all.jobs.length) { job = all.jobs[0].id; return roster(); }
  jobPage(all);
}
$("kind").onchange = () => {
  const kind = $("kind").value;
  $("which").hidden = kind === "research"; $("work").hidden = kind === "catch_up"; $("work").placeholder = KINDS[kind].hint;
};
$("kind").onchange();
$("give").onsubmit = async (e) => {
  e.preventDefault();
  const kind = $("kind").value, what = $("work").value.trim();
  if (kind !== "catch_up" && !what) return $("work").focus();
  if (await send({ say: KINDS[kind].say(what, $("repo").value) })) { $("work").value = ""; job = 0; look(); }
};

$("all-jobs").onclick = () => { whose = ""; look(); };

// ---- the crew ----

const PAINTS = ["blue", "green", "red", "violet", "orange", "silver"], TAKES = { research: "Research", catch_up: "Catching up", fix: "Fixes" };
// crew.webp has a paint in each column and a badge in each row, the last for several kinds of job.
function portrait(box, { paint, takes }) {
  const row = takes.length === 1 ? Object.keys(TAKES).indexOf(takes[0]) : 3;
  box.classList.add("one");
  box.style.backgroundPosition = `${PAINTS.indexOf(paint) * 20}% ${(row * 100) / 3}%`;
  return box;
}
let member = null, dirty = false, crew;   // The picked one's number; 0 is someone new.
function choice(type, name, value, words, inside) {
  const l = el("label"), box = Object.assign(el("input"), { type, name, value });
  l.append(box, inside || words); if (inside) { l.title = words; box.setAttribute("aria-label", words); }
  return l;
}
$("m-paint").append(...PAINTS.map((p) => choice("radio", "paint", p, p.charAt(0).toUpperCase() + p.slice(1), el("i", "", p))));
$("m-takes").append(...Object.entries(TAKES).map(([k, words]) => choice("checkbox", "takes", k, words)));
const ticked = (name) => [...$("member").querySelectorAll(`input[name=${name}]:checked`)].map((b) => b.value);
const tick = (name, values) => { for (const b of $("member").querySelectorAll(`input[name=${name}]`)) b.checked = values.includes(b.value); };
function pick(id) { member = id; dirty = false; delete seen.member; if (crew) crewPage(crew); }
function crewPage(all) {
  crew = all;
  const { on, members, used, limit, repos } = all;
  if (member === null || (member && !members.some((m) => m.id === member))) { member = members[0]?.id ?? 0; dirty = false; }
  const m = members.find((m) => m.id === member);
  const now = (m) => (m.on ? `On job ${m.on.id}: ${titled(m.on)}` : m.used ? `Free. ${dollars(m.used)} today` : "Free");
  if (changed("crew", [members, member])) {
    $("crew").replaceChildren(...members.map((m) => {
      const li = el("li"), b = press("", `${m.name}. ${now(m)}`, () => pick(m.id)), words = el("span", m.name);
      words.append(el("small", now(m))); b.append(portrait(el("i"), m), words);
      if (m.id === member) b.setAttribute("aria-current", "true"); li.append(b);
      return li;
    }));
    if (!members.length) $("crew").append(el("p", "Nobody yet. He does the jobs himself, one at a time."));
  }
  $("spent").textContent = on ? `${dollars(used)} of ${dollars(limit)} today` : "Jobs are switched off";
  $("doing").textContent = m ? (m.on ? `On job ${m.on.id}` : `${m.name} is free`) : "Someone new";
  $("why").textContent = m?.on ? `You asked: ${titled(m.on)}` : m ? "Jobs you give without a name go to whoever is free." : "Give them a name, a paint and something to do.";
  if (m) $("m-used").textContent = `dollars a day, ${dollars(m.used)} used`; else $("m-used").textContent = "dollars a day";
  // Not under someone's hands.
  if (!dirty && changed("member", [m && { ...m, on: !!m.on, used: 0 }, repos, member])) {
    const spare = PAINTS.find((p) => !members.some((m) => m.paint === p)) || "blue";
    const is = m || { name: "", paint: spare, takes: ["research"], orders: "", dollars: 2, repos: null, jobs: 0 };
    $("member-title").textContent = m ? m.name : "Someone new";
    $("m-name").value = is.name; $("m-orders").value = is.orders; $("m-dollars").value = is.dollars;
    // Those ticked before stay on show, even if they have gone.
    const names = [...new Set([...repos, ...(is.repos || [])])];
    $("m-repos").replaceChildren(...names.map((r) => choice("checkbox", "repos", r, r)));
    tick("paint", [is.paint]); tick("takes", is.takes); tick("repos", is.repos || []);
    $("m-all").value = is.repos ? "some" : "all";
    const save = el("button", m ? "Save" : "Take them on", "yes"), acts = [save];
    if (is.jobs) acts.push(press(`See ${is.jobs === 1 ? "the job" : `all ${is.jobs} jobs`}`, `See the jobs of ${is.name}`, () => { whose = is.name; job = 0; open("jobs"); }));
    if (m) acts.push(remover(m.name, { let_go: m.id }, `Let ${m.name} go`, `Let ${m.name} go for good`));
    $("m-acts").replaceChildren(...acts);
  }
  $("m-repos").hidden = $("m-all").value === "all";
  portrait($("face"), { paint: ticked("paint")[0], takes: ticked("takes") });
}
$("member").oninput = () => { dirty = true; crewPage(crew); };
$("member").onsubmit = async (e) => {
  e.preventDefault();
  const known = new Set(crew.members.map((m) => m.id)), id = member;
  const wish = { id, name: $("m-name").value, paint: ticked("paint")[0], takes: ticked("takes"), orders: $("m-orders").value, repos: $("m-all").value === "all" ? null : ticked("repos"), dollars: Number($("m-dollars").value) };
  if (!(await send({ save_member: wish }))) return;
  const all = (m) => JSON.stringify([m.name.trim(), m.paint, m.takes, m.orders.trim(), m.repos, m.dollars]);
  const kept = crew.members.find((m) => (id ? m.id === id : !known.has(m.id)) && all(m) === all(wish));
  // Refused: he has said why, and what was typed stays.
  if (kept) pick(kept.id);
};
$("hire").onclick = () => { pick(0); $("m-name").focus(); };
async function muster() {
  const got = await fetch("/panel/crew");
  if (!got.ok) throw new Error(got.status);
  crewPage(await got.json());
}

// ---- the guide: what he can do, and a button to try it ----

let topics, topic = 0;
function thing(t) {
  const li = el("li"), words = el("div"), name = t.say || t.how;
  words.append(el("b", name, t.say ? "typed" : ""), el("small", t.text)); li.append(words);
  const act = t.go ? ["Open", () => open(t.go)]
    : t.fill ? ["Fill in", () => { $("words").value = t.say; $("words").focus(); }]
    : t.say || t.do ? ["Try it", async (b) => { b.disabled = true; await send(t.do ? { perform: t.do } : { say: t.say }); b.disabled = false; }] : null;
  if (act) { const b = press(act[0], `${act[0]}: ${name}`, act[1]); b.className = act[0] === "Try it" ? "yes" : ""; li.append(b); }
  return li;
}
async function guide() {
  try {
    if (!topics) {
      const got = await fetch("/panel/guide.json");
      if (!got.ok) throw new Error(got.status);
      topics = await got.json();
    }
  } catch { $("topic").textContent = "The guide didn't load"; $("about").textContent = "Press Guide to try again."; return; }
  $("topics").replaceChildren(...topics.map((t, i) => {
    const li = el("li"), b = press(t.title, t.title, () => { topic = i; guide(); $("things-box").scrollTop = 0; $("topics").children[i].firstChild.focus(); });
    if (i === topic) b.setAttribute("aria-current", "true"); li.append(b);
    return li;
  }));
  $("topic").textContent = topics[topic].title; $("about").textContent = topics[topic].about;
  $("things").replaceChildren(...topics[topic].things.map(thing));
}

// ---- talking to the brain ----

let shut = false, turnNumber = 0;
function closed() {
  shut = true;
  link(false, "This page has been closed. Type panel to Skipper to open it again.");
}
async function look() {
  if (shut || document.hidden) return;
  const mine = ++turnNumber;
  try {
    const got = await fetch("/panel/state");
    if (got.status === 401) return closed();
    if (!got.ok) throw new Error(got.status);
    const state = await got.json();
    // An answer from before the latest press would put things back.
    if (mine === turnNumber && !pressing) show(state);
    if (page === "memory") await recall();
    if (page === "jobs") await roster();
    if (page === "crew") await muster();
  } catch { link(false, "No answer from the brain. Trying again."); }
}
let hush;
function reply(text) {
  $("reply").textContent = text; document.body.classList.toggle("replying", !!text);
  clearTimeout(hush); hush = setTimeout(() => reply(""), REPLY_LASTS + 40 * text.length);
  if (!text) clearTimeout(hush);
}
/** True if it got there. */
async function send(wish) {
  if (shut) return false;
  pressing++; document.body.classList.add("busy");
  let sent = false;
  try {
    const got = await fetch("/panel/do", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(wish) });
    if (got.status === 401) closed();
    else if (!got.ok) reply("That didn't go through. Try it again.");
    else { reply((await got.json()).reply); sent = true; }
  } catch { reply("No answer from the brain. Try it again in a moment."); }
  pressing--;
  // Redraw what was pressed even if nothing came of it.
  for (const part in seen) delete seen[part];
  await look();
  return sent;
}
function form(id, box, wish) {
  $(id).onsubmit = async (e) => {
    e.preventDefault();
    const text = box.value.trim();
    // Kept if it didn't get there.
    if (text && (await send(wish(text))) && box.value.trim() === text) box.value = "";
  };
}
form("add", $("add").elements[0], (text) => ({ say: `add ${text}` }));
form("teach", $("teach").elements[0], (text) => ({ remember: text }));
form("say", $("words"), (text) => ({ say: text }));
$("quiet").onchange = (e) => send({ say: e.target.checked ? "quiet" : "wake up" });
$("go").onclick = () => {
  if (focusEnds > Date.now()) return send({ say: "stop" });
  const minutes = Math.min(180, Math.max(5, Math.round(+$("mins").value) || 45));
  $("mins").value = minutes;
  send({ say: `focus ${minutes}m` });
};
document.addEventListener("visibilitychange", look);
second(); setInterval(second, 1000);
open(job ? "jobs" : "today"); setInterval(look, EVERY);
