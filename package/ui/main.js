// Names and errors come from agents and other machines, so they go in as text, never as HTML.

// The window runs at most 6 calls of a panel at once. A machine that sleeps holds its read for
// long, so the reads keep 2 of them free for a click.
const READS = 4;
const KINDS = { this_computer: "This computer", remote_sw8shop: "Remote sw8shop", ssh_host: "SSH host" };
const GB = 1e9;
const ALMOST_FULL = 0.9;

const words = (text) => text.trim().split(/\s+/).filter(Boolean);
const element = (tag, props = {}, ...children) => {
  const node = Object.assign(document.createElement(tag), props);
  node.append(...children);
  return node;
};
const size = (bytes) => {
  const gb = bytes / GB;
  return gb < 1000 ? `${gb < 100 ? gb.toFixed(1) : Math.round(gb)} GB` : `${(gb / 1000).toFixed(1)} TB`;
};
// "12.7 / 17.2 GB", or "412 GB / 2.0 TB" when the units differ.
const ofTotal = (used, total) => {
  const [a, b] = [size(used), size(total)];
  return a.slice(-2) === b.slice(-2) ? `${a.slice(0, -3)} / ${b}` : `${a} / ${b}`;
};
// The fraction for the bar, and its text.
const amount = (used, total) => (used == null ? [null, size(total)] : [used / total, ofTotal(used, total)]);
const full = (v) => v?.disk_total != null && v.disk_used != null && v.disk_used / v.disk_total >= ALMOST_FULL;

// The rows of one machine: [label, fraction or null, value, note or null, full].
function rows(v) {
  const out = [];
  if (v.memory_total != null) out.push(["Memory", ...amount(v.memory_used, v.memory_total)]);
  if (v.cores != null || v.cpu_use != null)
    out.push(["CPU", v.cpu_use == null ? null : v.cpu_use / 100,
      [v.cpu_use != null && `${Math.round(v.cpu_use)}%`, v.cores != null && `${v.cores} cores`].filter(Boolean).join(" · ")]);
  for (const g of v.gpus ?? []) {
    const memory = g.memory_total != null && g.memory_used != null && `${ofTotal(g.memory_used, g.memory_total)} memory`;
    out.push(["GPU", g.use == null ? null : g.use / 100, g.use == null ? null : `${Math.round(g.use)}%`,
      [g.name, memory].filter(Boolean).join(" · ") || null]);
  }
  if (v.disk_total != null) {
    const [fraction, text] = amount(v.disk_used, v.disk_total);
    out.push(["Disk", fraction, full(v) ? `${size(v.disk_total - v.disk_used)} free` : text, null, full(v)]);
  }
  return out;
}

// `look` is undefined while it reads, else { error } or { values }.
function values(look) {
  if (look?.error) return element("p", { className: "error", textContent: look.error });
  // While it reads: the three rows that nearly every machine has, so the card does not grow much when the values come.
  const list = look ? rows(look.values) : [["Memory", 0, "…"], ["CPU", 0, "…"], ["Disk", 0, "…"]];
  const box = element("div", { className: look ? "values" : "values reading" });
  for (const [label, fraction, value, note, isFull] of list) {
    box.append(element("span", { className: "label", textContent: label }));
    if (fraction != null)
      box.append(element("span", { className: isFull ? "bar full" : "bar", ariaHidden: "true" },
        element("i", { style: `width: ${Math.min(100, Math.max(0, fraction * 100)).toFixed(1)}%` })));
    if (value != null) box.append(element("span", { className: isFull ? "value full" : "value", textContent: value }));
    if (note) box.append(element("small", { className: "note", textContent: note }));
  }
  return box;
}

// `computer`: open for the whole computer, without a project. `pair` opens the form of the window that pairs with a
// remote sw8shop, and is missing where that form does not work.
function mount(root, { runAction, computer, pair }) {
  root.innerHTML = `<style>
  .machines { max-width: 760px; padding: 18px 20px 24px; color: var(--text); font: 13px/1.4 var(--ui); }
  .machines :is(button, input) { margin: 0; font: inherit; color: inherit; }
  .machines button { cursor: default; }
  .machines :is(p, h3) { margin: 0; font-size: inherit; }
  .plain { min-height: 30px; padding: 0 12px; border: 1px solid var(--edge); border-radius: 8px; background: none; font-weight: 600; white-space: nowrap; }
  .plain:hover { background: var(--tab); }
  .plain.strong { border-color: var(--here); background: var(--here); color: var(--on-here); }
  .field { min-width: 0; min-height: 30px; padding: 6px 10px; border: 1px solid var(--edge); border-radius: 8px; background: var(--sheet); }
  .machines :is(button, input):focus-visible { outline: 2px solid var(--here); outline-offset: 2px; }

  header { display: flex; align-items: center; gap: 12px; margin-bottom: 14px; }
  header p { flex: 1; color: var(--muted); }
  header p.error { color: var(--state-error); }

  ul { margin: 0; padding: 0; list-style: none; }
  li { padding: 12px 14px 14px; border: 1px solid var(--line); border-radius: 14px; background: var(--field); }
  li + li { margin-top: 10px; }

  .head { display: grid; grid-template-columns: minmax(0, 1fr) auto auto; align-items: center; gap: 0 8px; }
  .who { min-width: 0; }
  .name { font-size: 15px; font-weight: 720; overflow-wrap: anywhere; }
  .off .name { color: var(--muted); }
  .warn { display: inline-flex; align-items: center; gap: 5px; margin-left: 8px; color: var(--state-blocked); font-size: 12px; font-weight: 650; white-space: nowrap; }
  .warn::before { content: ""; width: 8px; height: 8px; border-radius: 2px; background: currentColor; }
  .kind { display: block; color: var(--muted); font-size: 12px; overflow-wrap: anywhere; }
  .kind code { font: 12px var(--mono); }
  .tools { display: flex; gap: 2px; }
  .tools button { min-height: 26px; padding: 0 8px; border: 0; border-radius: 8px; background: none; color: var(--muted); font-size: 12px; font-weight: 600; }
  .tools button:hover { background: var(--hover); color: var(--text); }
  .head > .field { padding: 2px 8px; font-size: 15px; font-weight: 720; }
  .head > .tools .plain { min-height: 28px; font-size: 12px; }

  /* Always at the right end of the first line. */
  input[role=switch] { grid-area: 1 / -2; appearance: none; width: 26px; height: 16px; margin: 0 4px; border-radius: 8px; box-shadow: inset 0 0 0 1px var(--edge);
    background: radial-gradient(circle at 8px 50%, var(--edge) 4px, #0000 4.5px) var(--tab); }
  input[role=switch]:checked { box-shadow: none; background: radial-gradient(circle at 18px 50%, var(--sheet) 5px, #0000 5.5px) var(--here); }
  input[role=switch]:disabled { opacity: .45; }

  /* One row for each value: label, bar, number. The number column has one width in every card, so all bars end in one line. */
  .values { display: grid; grid-template-columns: 4.6em minmax(0, 1fr) 9.5em; align-items: center; gap: 7px 12px; margin-top: 12px; }
  .label { grid-column: 1; color: var(--muted); font-size: 12px; }
  .bar { grid-column: 2; height: 8px; overflow: hidden; border-radius: 4px; background: var(--tab); }
  .bar i { display: block; height: 100%; border-radius: 4px; background: var(--edge); }
  .value { grid-column: 3; text-align: right; font-weight: 650; font-variant-numeric: tabular-nums; white-space: nowrap; }
  .note { grid-column: 2 / -1; color: var(--muted); font-size: 12px; overflow-wrap: anywhere; }
  .value + .note { margin-top: -5px; }
  .bar.full i { background: var(--state-blocked); }
  .full.value { color: var(--state-blocked); font-weight: 720; }
  .reading .bar { opacity: .6; }
  .reading .value { color: var(--muted); font-weight: 400; }
  .error { margin-top: 10px; color: var(--state-error); overflow-wrap: anywhere; user-select: text; }

  .ask { display: flex; flex-wrap: wrap; justify-content: flex-end; align-items: center; gap: 8px; margin-top: 12px; padding-top: 12px; border-top: 1px solid var(--line); }
  .ask p { flex: 1 1 18em; }

  form { margin-top: 20px; }
  .machines form h3 { margin-bottom: 6px; font-weight: 650; }
  form div { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, .6fr) auto; gap: 8px; }

  .pair { margin-top: 14px; }
  .pair p { margin-top: 6px; color: var(--muted); font-size: 12px; }

  /* Without the switch its column is empty: the buttons take its gap, and plain ones also their own padding. */
  @media (min-width: 521px) {
    .head > .tools:last-child { margin-right: -8px; }
    .head > .who + .tools:last-child { margin-right: -16px; }
  }

  /* A phone, and the narrowest sheet of the window. */
  @media (max-width: 520px) {
    .machines { padding: 12px 12px 20px; }
    li { padding: 12px; }
    /* Rename and Remove go under the name, so the name and its target keep the width. */
    .head { grid-template-columns: minmax(0, 1fr) auto; }
    .who + .tools { grid-area: 2 / 1; justify-self: start; margin-left: -8px; }
    .ask p { flex-basis: 100%; }
    .values { grid-template-columns: 4.2em minmax(0, 1fr) 8.6em; gap: 7px 10px; }
    form div { grid-template-columns: minmax(0, 1fr); }
    form .plain { justify-self: end; }
  }
  @media (pointer: coarse) { .tools button, .plain { min-height: 44px; } }
</style>
  <div class=machines>
    <header><p role=status></p><button class=plain>Refresh</button></header>
    <ul aria-label=Machines></ul>
    <form>
      <h3>Add an SSH host</h3>
      <div>
        <input class=field name=target aria-label="SSH target" placeholder="SSH target, for example me@build.local" required
          autocomplete=off autocapitalize=off autocorrect=off spellcheck=false>
        <input class=field name=name aria-label=Name placeholder="Name (optional)" autocomplete=off>
        <button class="plain strong">Add</button>
      </div>
    </form>
  </div>`;
  const [state, refresh, list, form] = ["header p", "header button", "ul", "form"].map((s) => root.querySelector(s));
  let machines = [];
  // By target, "" for this computer: the look of the last read, and the parts of its card on screen.
  const seen = new Map();
  const cards = new Map();
  // The machine whose name or removal is open: { key, mode: "rename" | "remove", text }. The list can be drawn again
  // meanwhile, so `text` keeps what the user typed.
  let editing = null;

  const say = (text, error = false) => {
    state.textContent = text;
    state.classList.toggle("error", error);
  };
  const failed = (error) => say(error.message, true);
  const button = (text, onclick, className = "") => element("button", { type: "button", className, textContent: text, onclick });

  // Values come in after the list, so they change only their own card and leave an open name field alone.
  const paint = (key) => {
    const card = cards.get(key);
    if (!card) return;
    const look = seen.get(key);
    const box = values(look);
    card.values.replaceWith(box);
    card.values = box;
    if (full(look?.values)) card.name?.after(card.warn);
    else card.warn.remove();
  };
  const close = () => {
    editing = null;
    show();
  };
  const done = (out) => {
    editing = null;
    take(out);
  };

  const power = (machine, key, label) => {
    const toggle = element("input", { type: "checkbox", checked: machine.on });
    toggle.setAttribute("role", "switch");
    toggle.setAttribute("aria-label", `${label} for this project`);
    toggle.onchange = () => {
      toggle.disabled = true;
      runAction(toggle.checked ? "on" : "off", key ? [key] : []).then(take, (error) => {
        toggle.checked = !toggle.checked;
        toggle.disabled = false;
        failed(error);
      });
    };
    return toggle;
  };

  const card = (machine) => {
    const key = machine.ssh ?? "";
    const label = machine.name ?? machine.called ?? machine.ssh ?? "This computer";
    const head = element("div", { className: "head" });
    const parts = { warn: element("span", { className: "warn", textContent: "Disk almost full" }) };
    if (editing?.key === key && editing.mode === "rename") {
      const input = element("input", { className: "field", value: editing.text ?? machine.name ?? "", placeholder: "Name, empty clears it" });
      input.setAttribute("aria-label", `New name of ${label}`);
      const save = () => runAction("rename", [key, ...words(input.value)]).then(done, failed);
      input.oninput = () => (editing.text = input.value);
      input.onkeydown = (event) => (event.key === "Enter" ? save() : event.key === "Escape" && close());
      head.append(input, element("div", { className: "tools" }, button("Save", save, "plain strong"), button("Cancel", close, "plain")));
      queueMicrotask(() => input.focus());
    } else {
      const kind = KINDS[machine.kind] === label ? "" : KINDS[machine.kind];
      const line = element("small", { className: "kind" }, kind);
      if (machine.ssh && machine.ssh !== label) line.append(kind ? " · " : "", element("code", { textContent: machine.ssh }));
      parts.name = element("b", { className: "name", textContent: label });
      head.append(element("div", { className: "who" }, parts.name, ...(line.textContent ? [line] : [])));
      const open = (mode) => () => {
        editing = { key, mode };
        show();
      };
      if (machine.ssh) head.append(element("div", { className: "tools" }, button("Rename", open("rename")), button("Remove", open("remove"))));
    }
    if (!computer) head.append(power(machine, key, label));
    parts.values = element("div");
    const row = element("li", { className: machine.on === false ? "off" : "" }, head, parts.values);
    if (editing?.key === key && editing.mode === "remove") {
      const also = machine.kind === "remote_sw8shop" ? " and from the sidebar of the window" : "";
      const remove = () =>
        runAction("remove", [key]).then((out) => {
          seen.delete(key);
          done(out);
        }, failed);
      row.append(element("div", { className: "ask" },
        element("p", { textContent: `Remove ${label} from this computer? It goes from every project of this computer${also}.` }),
        button("Remove", remove, "plain strong"), button("Cancel", close, "plain")));
    }
    cards.set(key, parts);
    paint(key);
    return row;
  };
  const show = () => {
    cards.clear();
    list.replaceChildren(...machines.map(card));
  };
  const take = (out) => {
    machines = JSON.parse(out);
    if (computer) say("");
    else say(machines.some((m) => m.on) ? "Agents of this project use the machines that are on." : "The project uses no machine yet. Turn one on.");
    show();
  };
  const read = (machine) => {
    const key = machine.ssh ?? "";
    seen.delete(key);
    paint(key);
    return runAction("values", key ? [key] : []).then(
      (out) => {
        const look = JSON.parse(out);
        seen.set(key, look.error ? { error: look.error } : { values: look });
      },
      (error) => seen.set(key, { error: error.message }),
    ).then(() => paint(key));
  };
  // One line of machines for all loads: a second load during the first must not start more than READS reads.
  let waiting = [];
  let readers = 0;
  const reader = async () => {
    readers += 1;
    while (waiting.length) await read(waiting.shift());
    readers -= 1;
    refresh.disabled = readers > 0;
  };
  const load = () => {
    refresh.disabled = true;
    runAction("all").then((out) => {
      take(out);
      waiting = [...machines];
      while (waiting.length && readers < READS) reader();
    }, (error) => {
      failed(error);
      refresh.disabled = readers > 0;
    });
  };

  refresh.onclick = load;
  if (pair) {
    form.after(element("div", { className: "pair" },
      button("Add a remote sw8shop…", () => pair().then(load, failed), "plain"),
      element("p", { textContent: "Another computer that runs sw8shop. The two pair with each other." })));
  }
  form.addEventListener("submit", (event) => {
    event.preventDefault();
    const { target, name } = form.elements;
    const add = form.querySelector("button");
    add.disabled = true;
    runAction("add", [target.value.trim(), ...words(name.value)])
      .then(() => {
        form.reset();
        load();
      }, failed)
      .finally(() => (add.disabled = false));
  });
  load();
}
