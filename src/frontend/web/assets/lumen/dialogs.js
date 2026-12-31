/** Modal work: settings, highlights, actions, login, and Lich's own windows. */
import { commandToEditor, editorToCommand, macroEntries } from "../despana/macros.js";
import { h, icon, iconButton, emptyNote } from "./dom.js";
import { buttonIcon, iconChoices } from "./icons.js";
import { backupPage } from "./backup.js";
import { actionData, keyField, keyProblem, keysPage } from "./keys-page.js";
import { showKey } from "./keys.js";
import { DEFAULT_DOLL, chooseDoll, sortStyles } from "./dolls.js";
import { STORY } from "./layout-model.js";
import { LichFrame } from "./lich-frame.js";
import { PANELS, describePanel } from "./panels.js";
import { BUTTON_SIZES, COLORS, CUSTOM, FONTS, THEMES, WOUND_MARKERS } from "./prefs.js";
import { quickChecklist } from "./quick.js";

/** Host settings that only affect the terminal, or features Lumen lacks. */
const HIDDEN_CATEGORIES = new Set(["Terminal", "Selection", "Focus", "Performance", "Sound", "Speech", "Web", "UI", "Appearance"]);

function field(label, control, note = "") {
  return h("label.field", null, h("span", null, label), control, note ? h("small", null, note) : null);
}

function statusLine() {
  const node = h("p.form-status", { role: "status" });
  return Object.assign(node, {
    say(text, error = false) {
      node.textContent = text;
      node.classList.toggle("error", error);
    },
  });
}

// ---- The settings dialog: a list of pages on the left, one page on the right -----

const PAGES = [
  { id: "appearance", title: "Appearance", icon: "palette", build: appearancePage },
  { id: "macros", title: "Actions", icon: "bolt", build: macrosPage },
  { id: "keys", title: "Keybinds", icon: "keyboard", build: keysPage },
  { id: "highlights", title: "Highlights", icon: "star", build: highlightsPage },
  { id: "doll", title: "Injury doll", icon: "bandage", build: dollPage },
  { id: "phone", title: "Phone", icon: "phone", build: phonePage },
  { id: "backup", title: "Backup", icon: "layers", build: backupPage },
  { id: "game", title: "Game settings", icon: "gear", build: gamePage },
];

/** Phones only set their look and sizes; the rest is set on a desktop and shared. */
export function settingsPages(device) {
  return device === "mobile" ? [{ ...PAGES.find(({ id }) => id === "phone"), title: "Theme, text and buttons" }] : PAGES;
}

export function openSettings(ctx, page = "appearance") {
  const existing = document.querySelector("dialog.settings");
  if (existing) existing.close();
  const body = h("div.settings-body");
  const nav = h("nav.settings-nav", { "aria-label": "Settings pages" });
  const dialog = h("dialog.settings", { "aria-label": "Settings" },
    h("header", null, h("h2", null, "Settings"), iconButton("close", "Close", () => dialog.close())),
    h("div.settings-main", null, nav, body));
  const pages = settingsPages(ctx.device);
  nav.hidden = pages.length < 2;
  const show = (id) => {
    const entry = pages.find((candidate) => candidate.id === id) || pages[0];
    nav.replaceChildren(...pages.map((candidate) => h("button", {
      "aria-current": candidate === entry ? "page" : null, onclick: () => show(candidate.id),
    }, icon(candidate.icon), candidate.title)));
    body.replaceChildren();
    body.scrollTop = 0;
    entry.build(body, ctx);
  };
  dialog.addEventListener("click", (event) => { if (event.target === dialog) dialog.close(); });
  dialog.addEventListener("close", () => dialog.remove());
  document.body.append(dialog);
  show(page);
  dialog.showModal();
}

/** Controls bound to preferences; `device` picks whose value they set. */
function prefControls(prefs, device = prefs.device) {
  return {
    /** `keyOf` is for a setting that depends on another one, like the font. */
    choices(key, options, className = "", keyOf = () => key) {
      const host = h("div.choices", { class: className });
      const paint = () => host.replaceChildren(...options.map((option) => h("button.choice", {
        "aria-pressed": String(prefs.get(keyOf(), device) === option.id), dataset: { [key]: option.id },
        onclick: () => { prefs.set({ [keyOf()]: option.id }, device); paint(); },
      }, option.name)));
      paint();
      prefs.listeners.add(function follow() {
        if (host.isConnected) paint();
        else prefs.listeners.delete(follow);
      });
      return host;
    },
    toggle: (key, label, note) => h("label.toggle", null,
      h("input", { type: "checkbox", checked: prefs.get(key, device), onchange: (event) => prefs.set({ [key]: event.target.checked }, device) }),
      h("span", null, label, h("small", null, note))),
    range(key, label, min, max, unit) {
      const value = h("output", null, `${prefs.get(key, device)}${unit}`);
      return h("div.range", null, h("input", {
        type: "range", min: String(min), max: String(max), value: String(prefs.get(key, device)), "aria-label": label,
        oninput: (event) => { prefs.set({ [key]: Number(event.target.value) }, device); value.textContent = `${event.target.value}${unit}`; },
      }), value);
    },
  };
}

function appearancePage(body, ctx) {
  const { choices, toggle, range } = prefControls(ctx.prefs);
  body.append(
    h("h3", null, "Theme"), themeControls(ctx.prefs),
    h("h3", null, "Font"), choices("font", FONTS, "fonts", () => ctx.prefs.fontKey),
    h("p.lead-note", null, "For game text. The Terminal theme remembers its own choice. Right-click any window to give it a font and size of its own."),
    h("h3", null, "Text size on desktops"), range("size", "Text size", 12, 28, " px"),
    h("p.lead-note", null, "Phones have their own theme, story background and text size, on the Phone page. The rest is shared by all your browsers."),
    h("h3", null, "Story window"),
    h("div.row", null, colorControl(ctx.prefs, "storyColor", "Background colour", "--surface")),
    h("p.lead-note", null, "How solid the background is. At 100% the scenery never shows through the story."),
    range("storyOpacity", "How solid the story background is", 0, 100, "%"),
    h("h3", null, "Room names"), roomNameControls(ctx.prefs, toggle),
    h("h3", null, "Display"),
    toggle("bold", "Bold in the story", "Creatures and highlights marked bold. Off keeps every line the same weight"),
    toggle("backdrop", "Scenic backdrop", "The landscape behind the windows. The Terminal theme never shows it"),
    toggle("prompts", "Show prompts", "The bare > lines between game messages"),
    toggle("numpad", "Numpad walks", "8 north, 5 out, 0 down, . up"),
    h("div.row", null, h("button.button", { onclick: () => { ctx.workspace.reset(); ctx.toast("Windows are back in their default places"); } }, "Reset window layout")),
  );
}

/**
 * A colour setting that may be left to the theme: `css` is the variable that
 * shows what it is now.
 */
function colorControl(prefs, key, label, css, device = prefs.device) {
  const now = () => {
    const root = document.documentElement;
    const [theme, own] = [root.dataset.theme, root.style.getPropertyValue(css)];
    if (device !== prefs.device) {
      // Put that device's theme on for the moment it takes to look.
      root.dataset.theme = prefs.baseThemeOf(device);
      root.style.removeProperty(css);
    }
    const probe = h("i", { style: { color: `var(${css})` } });
    document.body.append(probe);
    const [r, g, b] = getComputedStyle(probe).color.match(/[\d.]+/g).map(Number);
    probe.remove();
    root.dataset.theme = theme;
    if (own) root.style.setProperty(css, own);
    return `#${[r, g, b].map((value) => Math.round(value).toString(16).padStart(2, "0")).join("")}`;
  };
  const input = h("input", { type: "color", "aria-label": label, oninput: () => prefs.set({ [key]: input.value }, device) });
  const reset = h("button.button", { title: "Go back to the theme's colour", onclick: () => prefs.set({ [key]: "" }, device) }, "Reset");
  const paint = () => {
    input.value = prefs.get(key, device) || now();
    reset.hidden = !prefs.get(key, device);
  };
  paint();
  prefs.listeners.add(function follow() {
    if (input.isConnected) paint();
    else prefs.listeners.delete(follow);
  });
  return h("label.color", null, input, h("span", null, label), reset);
}

/** The built-in themes, Custom, and Custom's own colours while it is on. */
function themeControls(prefs, device = prefs.device) {
  const host = h("div");
  const pick = (theme) => {
    const now = prefs.get("theme", device);
    const fresh = theme === CUSTOM.id && now !== CUSTOM.id && COLORS.every(({ key }) => !prefs.get(key, device));
    prefs.set({ theme, ...(fresh ? { customBase: now } : {}) }, device);
  };
  let shown = null;
  const paint = () => {
    const theme = prefs.get("theme", device);
    const base = prefs.get("customBase", device);
    if (shown === `${theme}|${base}`) return;
    shown = `${theme}|${base}`;
    host.replaceChildren(
      h("div.choices.themes", null, [...THEMES, CUSTOM].map(({ id, name }) => h("button.choice", {
        "aria-pressed": String(theme === id), dataset: { theme: id }, onclick: () => pick(id),
      }, h("span.swatch"), name))),
      theme === CUSTOM.id ? h("div.custom-colors", null,
        h("label.color-base", null, "Start from", h("select", { onchange: (event) => prefs.set({ customBase: event.target.value }, device) },
          THEMES.map(({ id, name }) => h("option", { value: id, selected: id === base }, name)))),
        h("div.colors", null, COLORS.map(({ key, name, css }) => colorControl(prefs, key, name, css, device))),
        h("button.button", { onclick: () => prefs.set(Object.fromEntries(COLORS.map(({ key }) => [key, ""])), device) }, "Reset every colour")) : "");
  };
  paint();
  prefs.listeners.add(function follow() {
    if (host.isConnected) paint();
    else prefs.listeners.delete(follow);
  });
  return host;
}

/** The band behind room names: on or off, its colour, and how it will look. */
function roomNameControls(prefs, toggle) {
  return h("div.room-names", null,
    toggle("roomBand", "Highlight room names", "A coloured band behind them in the story"),
    h("div.row", null, colorControl(prefs, "roomColor", "Band colour", "--room-band"),
      h("div.lines.sample", null, h("div.line.room-title", null, h("span", null, "Town Square, Central", h("small", null, " 228"))))));
}

/** Which picture shows this character's wounds. Saved per character. */
function dollPage(body, ctx) {
  const paint = () => {
    const choice = { ...DEFAULT_DOLL, ...ctx.dolls.choice() };
    const profession = ctx.view()?.charInfo.profession;
    const { styles } = ctx.dolls;
    const tile = (style, name, doll) => h("button.doll-tile", {
      "aria-pressed": String(choice.style === style), onclick: () => { ctx.dolls.choose({ style }); paint(); },
    }, doll ? h("img", { src: doll.src, alt: "", loading: "lazy" }) : h("div.no-doll", null, icon("person")), h("span", null, name));
    const pick = (style) => chooseDoll({ ...choice, style }, profession, styles);
    const scroll = body.scrollTop;
    const { choices, toggle } = prefControls(ctx.prefs);
    body.replaceChildren(
      h("p.lead-note", null, `The doll for ${ctx.view()?.character || "this character"}, here, on phones and on the characters page.`),
      h("div.segmented.fit", { role: "group", "aria-label": "Figure" }, [["male", "Male figure"], ["female", "Female figure"]].map(([id, name]) => h("button", {
        "aria-pressed": String(choice.figure === id), onclick: () => { ctx.dolls.choose({ figure: id }); paint(); },
      }, name))),
      h("h3", null, "Wound markers"), choices("woundMarkers", WOUND_MARKERS),
      h("p.lead-note", null, "For every character and device. The characters page keeps its circles, and the simple drawing its colours."),
      toggle("hideMinorScars", "Hide rank 1 scars", "For every character and device"),
      h("div.doll-grid", null,
        tile("auto", profession ? `Match class (${profession})` : "Match class", pick("auto")),
        tile("drawn", "Simple drawing", null),
        sortStyles(styles).map((entry) => tile(entry.id, entry.name, pick(entry.id)))),
      styles.size ? "" : emptyNote("No doll pictures yet. Run tools/lumen/get-dolls, or put PNGs in global/images/dolls, then reload."));
    body.scrollTop = scroll;
  };
  paint();
}

/** On a phone, all there is to set. On a desktop, everything about phones. */
function phonePage(body, ctx) {
  const { choices, toggle, range } = prefControls(ctx.prefs, "mobile");
  const sizes = [
    h("h3", null, "Theme"), themeControls(ctx.prefs, "mobile"),
    h("h3", null, "Story background"), h("div.row", null, colorControl(ctx.prefs, "storyColor", "Background colour", "--surface", "mobile")),
    range("storyOpacity", "How solid the story background is", 0, 100, "%"),
    h("h3", null, "Text size"), range("size", "Text size on phones", 12, 28, " px"),
    h("h3", null, "Quick button size"), choices("buttonSize", BUTTON_SIZES),
    h("h3", null, "Quick button see-through"), range("buttonFade", "How see-through quick buttons are", 0, 80, "%"),
  ];
  if (ctx.device === "mobile") {
    body.append(...sizes, h("p.lead-note.spaced", null, "Fonts, highlights, actions and tabs are set in Lumen on a desktop and show up here."));
    return;
  }
  const { workspace } = ctx;
  const tabs = h("div.quick-list");
  const paintTabs = () => {
    const open = workspace.strip.tabs;
    const ids = [...open, ...workspace.streamIds().map((id) => `stream:${id}`), ...PANELS.map(({ id }) => id)];
    tabs.replaceChildren(...[...new Set(ids)].map((id) => h("label.pick", null,
      h("input", { type: "checkbox", checked: open.includes(id), disabled: id === STORY, onchange: (event) => {
        const { tabs: now, active } = workspace.strip;
        const next = event.target.checked ? [...now, id] : now.filter((tab) => tab !== id);
        workspace.commitStrip({ tabs: next, active: next.includes(active) ? active : STORY });
      } }),
      icon(describePanel(id, ctx).icon), h("span", null, describePanel(id, ctx).title))));
  };
  paintTabs();
  body.append(h("div.phone-page", null,
    h("div", null, ...sizes, toggle("backdrop", "Scenic backdrop", "On phones"),
      h("h3", null, "Tabs"), tabs,
      h("h3", null, "Quick buttons"), h("p.lead-note", null, "Actions that float over the phone's story. Hold one in the preview, or on the phone, to move them."),
      h("div.quick-list", null, quickChecklist(ctx))),
    h("div.phone-frame", null, h("iframe", { src: "./?device=mobile", title: "Phone preview", loading: "lazy" }))));
}

// ---- Host settings ----------------------------------------------------------------

function settingControl(entry) {
  const { type, options, min, max } = entry.kind;
  if (type === "bool") return h("input", { type: "checkbox", checked: Boolean(entry.value) });
  if (type === "int" || type === "float") {
    return h("input", { type: "number", min: min ?? null, max: max ?? null, step: type === "int" ? "1" : "any", value: String(entry.value) });
  }
  if (type === "enum") {
    const names = options.includes(entry.value) ? options : [entry.value, ...options];
    return h("select", null, names.map((name) => h("option", { value: name, selected: name === entry.value }, name)));
  }
  if (type === "list") return h("textarea", { rows: 3, value: (entry.value || []).join("\n"), placeholder: "One per line" });
  if (entry.sensitive) return h("input", { type: "password", autocomplete: "new-password", placeholder: entry.redacted ? "(unchanged)" : "" });
  return h("input", { type: "text", value: entry.value || "", spellcheck: false });
}

function readSetting(entry, control) {
  const { type } = entry.kind;
  if (type === "bool") return control.checked;
  if (type === "list") return control.value.split("\n").map((line) => line.trim()).filter(Boolean);
  if (type === "int" || type === "float") {
    const value = Number(control.value);
    if (!control.value.trim() || !Number.isFinite(value)) throw new Error("Enter a number");
    if (type === "int" && !Number.isInteger(value)) throw new Error("Enter a whole number");
    return value;
  }
  return control.value;
}

async function gamePage(body, ctx) {
  body.append(emptyNote("Loading…"));
  let catalog;
  try {
    ({ catalog } = await ctx.session.request("settings_get"));
  } catch (error) {
    body.replaceChildren(emptyNote(error.message));
    return;
  }
  const groups = Map.groupBy
    ? Map.groupBy(catalog, (entry) => entry.category)
    : catalog.reduce((all, entry) => all.set(entry.category, [...(all.get(entry.category) || []), entry]), new Map());
  body.replaceChildren(
    h("p.lead-note", null, `Saved on the host for ${ctx.view().character || "this character"}. Changes apply at once.`),
    ...[...groups].filter(([category]) => !HIDDEN_CATEGORIES.has(category))
      .sort(([a], [b]) => a.localeCompare(b))
      .map(([category, entries]) => h("details.group", null,
        h("summary", null, category, h("span.count", null, String(entries.length))),
        entries.map((entry) => {
          const status = h("output.saved");
          const control = settingControl(entry);
          control.addEventListener("change", async () => {
            if (entry.sensitive && !control.value) return;
            try {
              status.classList.remove("error");
              status.textContent = "Saving…";
              await ctx.session.request("settings_put", { key: entry.key, value: readSetting(entry, control), scope: "character" });
              status.textContent = "Saved";
            } catch (error) {
              status.classList.add("error");
              status.textContent = error.message;
            }
          });
          return h("label.setting", { class: entry.kind.type }, h("span", null, entry.label, h("small", null, entry.description)), control, status);
        }))),
  );
}

// ---- Highlights --------------------------------------------------------------------

const HL_CHECKS = [
  ["bold", "Bold"], ["color_entire_line", "Color the whole line"], ["squelch", "Hide matching lines"],
  ["fast_parse", "Plain text, not a pattern"], ["silent_prompt", "Silent prompt"],
];
const HL_TEXTS = [
  ["category", "Category"], ["replace", "Replace match with"], ["stream", "Only in stream"], ["window", "Only in window"],
  ["redirect_to", "Send to window"], ["set_status", "Turn status on"], ["clear_status", "Turn status off"],
  ["sound", "Sound"], ["rumble", "Rumble"],
];
const HL_NUMBERS = [["status_duration", "Status lasts (seconds)"], ["sound_volume", "Sound volume (0–1)"]];

async function highlightsPage(body, ctx) {
  let scope = "global";
  let rules = {};
  const load = async () => {
    body.replaceChildren(emptyNote("Loading…"));
    try {
      ({ rules } = await ctx.session.request("highlights_get", { scope }));
      list();
    } catch (error) {
      body.replaceChildren(emptyNote(error.message));
    }
  };

  function list(query = "") {
    const rows = h("div.rule-list");
    const paint = (text) => {
      const words = text.toLowerCase();
      const names = Object.keys(rules).filter((name) => `${name} ${rules[name].pattern}`.toLowerCase().includes(words))
        .sort((a, b) => a.localeCompare(b));
      rows.replaceChildren(...(names.length ? names.map((name) => {
        const { fg, bg, pattern, bold } = rules[name];
        return h("button.rule", { onclick: () => edit(name) },
          h("span.sample", { class: bold ? "bold" : null, style: { color: fg, "background-color": bg } }, name),
          h("code", null, pattern));
      }) : [emptyNote("No rules match")]));
    };
    const search = h("input", { type: "search", placeholder: "Find a rule", "aria-label": "Find a rule", value: query, oninput: () => paint(search.value) });
    body.replaceChildren(
      h("div.toolbar", null,
        h("div.segmented", null, [["global", "All characters"], ["character", "This character"]].map(([id, name]) => h("button", {
          "aria-pressed": String(scope === id), onclick: () => { scope = id; load(); },
        }, name))),
        search,
        h("button.button.primary", { onclick: () => edit("") }, icon("plus"), "New rule")),
      rows);
    paint(query);
  }

  function edit(name) {
    const rule = name ? rules[name] : { fg: "#ffd977" };
    const status = statusLine();
    const inputs = {};
    const text = (key, value, props = {}) => (inputs[key] = h("input", { type: "text", spellcheck: false, value: value ?? "", ...props }));
    const color = (key, label) => {
      const pick = h("input", { type: "color", value: /^#[0-9a-f]{6}$/i.test(rule[key] || "") ? rule[key] : "#ffd977", oninput: () => { on.checked = true; preview(); } });
      const on = h("input", { type: "checkbox", checked: Boolean(rule[key]), onchange: () => preview() });
      inputs[key] = { get value() { return on.checked ? pick.value : ""; } };
      return h("div.field", null, h("span", null, label), h("div.row", null, on, pick));
    };
    const sample = h("p.sample.big", null, "Sample game text");
    const preview = () => {
      sample.style.color = inputs.fg.value;
      sample.style.backgroundColor = inputs.bg.value;
      sample.classList.toggle("bold", inputs.bold.checked);
    };
    const checks = HL_CHECKS.map(([key, label]) => h("label.toggle", null,
      (inputs[key] = h("input", { type: "checkbox", checked: Boolean(rule[key]), onchange: () => preview() })), h("span", null, label)));
    const save = async (event) => {
      event.preventDefault();
      const next = { ...rule, pattern: inputs.pattern.value };
      const title = inputs.name.value.trim();
      if (!title || !next.pattern.trim()) {
        status.say("A rule needs a name and something to match.", true);
        return;
      }
      for (const [key] of HL_CHECKS) next[key] = inputs[key].checked;
      for (const [key] of [...HL_TEXTS, ["fg"], ["bg"]]) {
        if (inputs[key].value.trim()) next[key] = inputs[key].value.trim();
        else delete next[key];
      }
      for (const [key] of HL_NUMBERS) {
        const value = parseFloat(inputs[key].value);
        if (Number.isFinite(value)) next[key] = value;
        else delete next[key];
      }
      if (next.redirect_to) next.redirect_mode ??= "redirect_copy";
      else delete next.redirect_mode;
      try {
        status.say("Saving…");
        ({ rules } = await ctx.session.request("highlight_put", { scope, name: title, rule: next }));
        if (name && name !== title) ({ rules } = await ctx.session.request("highlight_delete", { scope, name }));
        list();
      } catch (error) {
        status.say(error.message, true);
      }
    };
    const remove = async () => {
      if (!confirm(`Delete the rule “${name}”?`)) return;
      try {
        ({ rules } = await ctx.session.request("highlight_delete", { scope, name }));
        list();
      } catch (error) {
        status.say(error.message, true);
      }
    };
    body.replaceChildren(h("form.editor", { onsubmit: save },
      h("button.back", { onclick: () => list() }, icon("back"), "All rules"),
      sample,
      field("Name", text("name", name)),
      field("Match", text("pattern", rule.pattern), "Text or a regular expression"),
      h("div.pair", null, color("fg", "Text color"), color("bg", "Background")),
      checks,
      h("details.group", null, h("summary", null, "More options"),
        HL_TEXTS.map(([key, label]) => field(label, text(key, rule[key]))),
        HL_NUMBERS.map(([key, label]) => field(label, text(key, rule[key], { inputmode: "decimal" })))),
      status,
      h("div.row.end", null,
        name ? h("button.button.danger", { onclick: remove }, "Delete") : null,
        h("button.button.primary", { type: "submit" }, "Save rule"))));
    preview();
  }

  await load();
}

// ---- Actions (macros) -----------------------------------------------------------------

function macrosPage(body, ctx) {
  const list = () => {
    const entries = macroEntries(ctx.view()?.macros);
    const groups = new Map();
    for (const entry of entries) groups.set(entry.group || "Floating", [...(groups.get(entry.group || "Floating") || []), entry]);
    body.replaceChildren(
      h("div.toolbar", null, h("p.lead-note", null, "Buttons for the Actions panel. Pick which ones float on phones under Phone."),
        h("button.button.primary", { onclick: () => edit(null) }, icon("plus"), "New action")),
      ...(ctx.macros.problems.length ? [h("p.form-status.error", null, ctx.macros.problems.join(" "))] : []),
      ...[...groups].map(([name, rows]) => h("section", null, h("h3", null, name), rows.map(({ group, button }) => h("button.rule", {
        disabled: !button.editable, title: button.editable ? "Edit" : "Edit this one in macros.toml",
        onclick: () => edit({ group, button }),
      }, icon(buttonIcon(button)), h("span", null, button.label),
      h("code", null, button.options?.length ? `${button.options.length} choices` : commandToEditor(button.command).replace(/\n/g, " ⏎ ")),
      button.hotkey ? h("kbd", null, showKey(button.hotkey)) : null)))),
    );
    if (!entries.length) body.append(emptyNote("No actions yet"));
  };

  const edit = (entry) => {
    const button = entry?.button || {};
    const status = statusLine();
    const label = h("input", { type: "text", value: button.label || "", required: true, maxLength: 40 });
    const names = [...new Set((ctx.view().macros?.groups || []).map(({ name }) => name))];
    const group = h("input", { type: "text", value: entry ? entry.group || "" : ctx.prefs.get("macroGroup") || names[0] || "Basics", list: "macro-groups" });
    const command = h("textarea", { rows: 4, value: commandToEditor(button.command), spellcheck: false, placeholder: "incant 101\n;bigshot" });
    let hotkey = button.hotkey || "";
    const shortcut = keyField({
      key: hotkey, label: "this action", check: (key) => keyProblem(ctx, key, { button }), onpick: (key) => { hotkey = key; },
    });
    const picture = iconPicker(button.icon, () => ({ label: label.value, command: command.value }));
    for (const box of [label, command]) box.addEventListener("input", () => picture.guess());
    const color = h("input", { type: "color", value: button.color || "#c9a35c" });
    const tint = h("input", { type: "checkbox", checked: Boolean(button.color) });
    color.addEventListener("input", () => { tint.checked = true; });
    const ask = h("input", { type: "checkbox", checked: Boolean(button.confirm) });
    const insert = h("input", { type: "checkbox", checked: Boolean(button.insert) });
    const complex = Boolean(button.options?.length || button.client);
    const send = (kind, data) => {
      try {
        ctx.dispatch({ kind, data });
        // The host answers with a fresh `macros` broadcast; show that.
        setTimeout(list, 350);
      } catch (error) {
        status.say(error.message, true);
      }
    };
    const save = (event) => {
      event.preventDefault();
      try {
        send("macro-save", {
          ...actionData({ group: null, button }),
          group: group.value.trim() || null,
          label: label.value.trim(),
          hotkey: hotkey || null,
          icon: picture.value,
          command: complex ? button.command || "" : editorToCommand(command.value),
          color: tint.checked ? color.value : null,
          confirm: ask.checked,
          insert: insert.checked,
          original: entry ? { group: entry.group, label: button.label } : null,
        });
      } catch (error) {
        status.say(error.message, true);
      }
    };
    body.replaceChildren(h("form.editor", { onsubmit: save },
      h("button.back", { onclick: list }, icon("back"), "All actions"),
      h("datalist", { id: "macro-groups" }, names.map((name) => h("option", { value: name }))),
      h("div.pair", null, field("Name", label), field("Set", group)),
      complex ? h("p.lead-note", null, "This action opens a menu; its choices are edited in macros.toml.")
        : field("Commands", command, "One per line. Anything you could type, including ;scripts."),
      h("div.pair", null, h("div.field", null, h("span", null, "Shortcut"), shortcut), h("div.field", null, h("span", null, "Color"), h("div.row", null, tint, color))),
      h("div.field", null, h("span", null, "Icon"), picture.el),
      h("label.toggle", null, ask, h("span", null, "Ask before sending")),
      h("label.toggle", null, insert, h("span", null, "Type it into the command line instead of sending")),
      status,
      h("div.row.end", null,
        entry ? h("button.button.danger", {
          onclick: () => { if (confirm(`Delete “${button.label}”?`)) send("macro-delete", { group: entry.group, label: button.label }); },
        }, "Delete") : null,
        h("button.button.primary", { type: "submit" }, "Save action"))));
  };
  list();
}

/** Pick a picture for an action, or leave it to its name. `like` describes the action. */
function iconPicker(chosen, like) {
  const picker = { el: h("div.icon-picker"), value: chosen || null, guess: () => { if (!picker.value) paint(); } };
  const now = h("button.button", { "aria-expanded": "false", onclick: () => {
    drawer.hidden = !drawer.hidden;
    now.setAttribute("aria-expanded", String(!drawer.hidden));
    if (!drawer.childElementCount) fill();
  } });
  const drawer = h("div.icon-drawer", { hidden: true });
  const names = new Map(iconChoices().flatMap(({ icons }) => icons.map(({ id, name }) => [id, name])));
  const paint = () => {
    now.replaceChildren(icon(buttonIcon({ ...like(), icon: picker.value })), names.get(picker.value) || "Chosen by its name", icon("chevron"));
    for (const node of drawer.querySelectorAll("[data-icon]")) node.setAttribute("aria-pressed", String(node.dataset.icon === (picker.value || "")));
  };
  const pick = (id) => { picker.value = id || null; paint(); };
  const fill = () => {
    const groups = iconChoices().map(({ name, icons }) => h("section", null, h("h4", null, name), icons.map((entry) => h("button.glyph", {
      title: entry.name, "aria-label": entry.name, dataset: { icon: entry.id }, onclick: () => pick(entry.id),
    }, icon(entry.id)))));
    const none = emptyNote("No icon by that name");
    none.hidden = true;
    const search = h("input", { type: "search", placeholder: "Find an icon", "aria-label": "Find an icon", autocomplete: "off",
      onkeydown: (event) => { if (event.key === "Enter") event.preventDefault(); },
      oninput: () => {
        const words = search.value.trim().toLowerCase();
        for (const group of groups) {
          const all = group.firstElementChild.textContent.toLowerCase().includes(words);
          for (const node of group.querySelectorAll(".glyph")) node.hidden = !all && !node.title.includes(words);
          group.hidden = !group.querySelector(".glyph:not([hidden])");
        }
        none.hidden = groups.some((group) => !group.hidden);
      } });
    drawer.append(h("div.toolbar", null, search,
      h("button.button", { dataset: { icon: "" }, onclick: () => pick("") }, "Choose by its name")), h("div.icon-grid", null, groups, none));
    paint();
  };
  picker.el.append(now, drawer);
  paint();
  return picker;
}

// ---- Full-size view of one panel --------------------------------------------------------

/** Lend a panel to a large dialog, then give it back to its dock. */
export function expandPanel(ctx, id) {
  const entry = ctx.workspace.panel(id);
  if (entry.host.closest("dialog")) {
    entry.host.closest("dialog").close();
    return;
  }
  const dialog = h("dialog.expanded", { "aria-label": entry.spec.title }, entry.host,
    iconButton("close", "Close", () => dialog.close(), { class: "expanded-close" }));
  dialog.addEventListener("close", () => {
    dialog.remove();
    ctx.workspace.render();
    entry.instance.resized?.(false);
  });
  dialog.addEventListener("click", (event) => { if (event.target === dialog) dialog.close(); });
  document.body.append(dialog);
  dialog.showModal();
  ctx.workspace.flush();
  entry.instance.shown?.();
  entry.instance.resized?.(true);
}

// ---- Connection screen --------------------------------------------------------------------

export class ConnectScreen {
  constructor(host, ctx) {
    this.host = host;
    this.ctx = ctx;
    this.profiles = null;
    this.phase = "";
    this.awaiting = false;
    this.notice = "";
  }

  /**
   * The host refuses some requests with a line of game text and no change of
   * state. This card covers the story, so repeat the line here.
   */
  noteText(line) {
    if (!this.awaiting) return;
    this.awaiting = false;
    this.notice = line.segments.map((segment) => segment.text).join("").trim();
    this.phase = "";
  }

  receiveProfiles(list) {
    this.profiles = list;
    this.phase = "";
    this.update(this.ctx.view());
  }

  /** Show, hide or redraw for the current connection. Returns true while shown. */
  update(view) {
    const { status } = view.connection;
    const session = view.session;
    const game = session?.session_control ? session.state : "connected";
    let phase = "";
    if (status === "denied") phase = "denied";
    else if (this.ctx.session.absent) phase = "absent";
    else if (!session) phase = "waiting";
    else if (game !== "connected" && game !== "reconnecting") phase = `game:${game}`;
    this.host.hidden = !phase;
    if (!phase) {
      this.phase = "";
      return false;
    }
    const key = `${phase}|${session?.error || ""}|${status}`;
    if (key === this.phase) return true;
    if (this.phase) this.notice = "";
    this.awaiting = false;
    this.phase = key;
    if (phase.startsWith("game:") && this.profiles === null) this.ctx.session.sendFrame("get_profiles");
    const card = phase === "denied" ? this.pairing()
      : phase === "absent" ? this.absent()
      : phase === "waiting" ? this.waiting("Reaching Vellum…")
        : /connecting|authenticating|launching/.test(phase) ? this.waiting(`Entering Elanthia${session.character ? ` as ${session.character}` : ""}…`)
          : this.login(session);
    this.host.replaceChildren(card);
    return true;
  }

  waiting(text) {
    return h("div.connect-card", null, h("div.spinner"), h("h1", null, text));
  }

  /** The page keeps retrying underneath, so it returns once they log in. */
  absent() {
    return h("div.connect-card", null, h("h1", null, "Not logged in"),
      h("p", null, "This character isn't running on the host. Log in from the characters page."),
      h("a.button.primary", { href: "characters" }, "All characters"));
  }

  pairing() {
    const token = h("input", { type: "password", autocomplete: "off", "aria-label": "Pairing token", placeholder: "Pairing token" });
    return h("form.connect-card", {
      onsubmit: (event) => {
        event.preventDefault();
        if (token.value.trim()) this.ctx.session.replacePairingToken(token.value);
      },
    }, h("h1", null, "Pair this browser"),
    h("p", null, "Each browser needs the pairing token once. Open the link that Vellum printed when it started, or paste the token here."),
    token, h("button.button.primary", { type: "submit" }, "Pair"));
  }

  login(session) {
    const connect = (data) => {
      if (!this.ctx.session.sendFrame("connect", data)) {
        this.ctx.toast("Not connected to Vellum", "error");
        return;
      }
      // The host reports progress next; until then, show the tap landed.
      this.awaiting = true;
      this.host.replaceChildren(this.waiting("Connecting…"));
    };
    const host = h("input", { type: "text", value: "127.0.0.1", spellcheck: false });
    const port = h("input", { type: "text", inputmode: "numeric", placeholder: "8000" });
    const starts = (profile) => profile.mode === "lich" && profile.custom_launch;
    return h("div.connect-card", null,
      h("h1", null, "Not in the game"),
      this.notice || session.error ? h("p.form-status.error", null, this.notice || session.error) : h("p", null, "Choose a character to continue."),
      (this.profiles || []).map((profile) => h("button.profile", {
        onclick: () => {
          const data = { profile: profile.name };
          if (profile.mode === "direct" && !profile.has_password) {
            const password = prompt(`Password for ${profile.name}`);
            if (!password) return;
            data.password = password;
          }
          connect(data);
        },
      }, icon("person"), h("strong", null, profile.name),
      h("small", null, starts(profile) ? "Log in through Lich" : profile.mode === "lich" ? `Lich on ${profile.host}:${profile.port}` : profile.game))),
      h("details.group", null, h("summary", null, "Attach to Lich"),
        h("form", {
          onsubmit: (event) => {
            event.preventDefault();
            connect({ mode: "lich", host: host.value.trim(), port: Number(port.value), character: session.character || undefined });
          },
        }, h("div.pair", null, field("Host", host), field("Port", port)),
        h("button.button.primary", { type: "submit" }, "Attach"))));
  }
}

// ---- Lich WebUI windows ---------------------------------------------------------------------

/** Script windows from Lich, drawn by the renderer the phone client uses. */
export class LichWindows {
  constructor(ctx) {
    this.ctx = ctx;
    this.open = new Map();
    /** Windows the host serves, by its id. */
    this.hosted = new Map();
    this.drafts = globalThis.WebuiCore.createDraftStore();
    this.renderer = globalThis.WebuiRender.create({
      drafts: this.drafts,
      seqOf: (page) => this.open.get(page)?.seq || 0,
      sendEvent: (page, cid, value) => ctx.session.sendFrame("webui_event", { page, cid, value: value ?? null }),
      imageSrc: (src) => (src.startsWith("/files/") ? ctx.assetUrl(`webui${src}`) : src),
      openPage: (page) => this.show(page),
      repaint: () => { for (const page of this.open.keys()) this.paint(page); },
    });
  }

  menuItems() {
    return [
      ...[...this.hosted.values()].map((entry) => ({ label: entry.name, icon: "window", hint: entry.popped ? "own window" : "open", run: () => this.reveal(entry) })),
      ...this.ctx.session.webui.pages.map((page) => ({
        label: page.title || page.id, icon: "window", hint: page.script, run: () => this.show(page.id),
      })),
    ];
  }

  show(page) {
    if (this.open.has(page)) {
      this.raise(this.open.get(page).el);
      return;
    }
    const spec = this.ctx.session.webui.pages.find((entry) => entry.id === page);
    const body = h("div.lich-body", null, emptyNote("Loading…"));
    const { el } = this.frame(spec?.title || page, body, () => this.close(page));
    if (spec?.size) el.style.width = `${Math.min(innerWidth - 32, spec.size[0] + 34)}px`;
    this.open.set(page, { el, body, seq: 0, tree: null });
    this.ctx.session.sendFrame("webui_subscribe", { page });
  }

  /** A window on the page: title bar to drag it by, close button, body. */
  frame(name, body, onclose) {
    const title = h("strong", null, name);
    const bar = h("header", null, icon("window"), title, iconButton("close", "Close", onclose));
    const el = h("section.lich-window", { role: "dialog", "aria-label": name }, bar, body);
    const offset = 60 + ((this.open.size + this.hosted.size) % 8) * 28;
    el.style.left = `${offset}px`;
    el.style.top = `${offset}px`;
    bar.addEventListener("pointerdown", (event) => {
      if (event.target.closest("button")) return;
      const [dx, dy] = [event.clientX - el.offsetLeft, event.clientY - el.offsetTop];
      bar.setPointerCapture(event.pointerId);
      // An iframe under the pointer would swallow the moves.
      el.classList.add("moving");
      const move = (moved) => {
        el.style.left = `${Math.max(0, Math.min(innerWidth - 80, moved.clientX - dx))}px`;
        el.style.top = `${Math.max(0, Math.min(innerHeight - 40, moved.clientY - dy))}px`;
      };
      bar.addEventListener("pointermove", move);
      bar.addEventListener("lostpointercapture", () => {
        el.classList.remove("moving");
        bar.removeEventListener("pointermove", move);
      }, { once: true });
    });
    el.addEventListener("pointerdown", () => this.raise(el));
    document.body.append(el);
    this.raise(el);
    return { el, title };
  }

  // Lich 5.28 and later serves its windows itself. `tui-host` runs Lich, so it
  // hears of each one and serves it to us as a page to put in an iframe.

  sessionName() {
    return /^(?:\/lumen)?\/s\/([^/]+)\//.exec(location.pathname)?.[1];
  }

  /** Listen for this character's windows. Called on every game connection. */
  watchHost() {
    const session = this.sessionName();
    if (!session) return; // Not behind tui-host.
    clearTimeout(this.hostRetry);
    this.host?.close();
    const url = `${location.origin.replace(/^http/, "ws")}/ws/${session}/windows`;
    const socket = new WebSocket(url);
    this.host = socket;
    let heard = false;
    socket.onopen = () => socket.send(JSON.stringify({ t: "auth", token: this.ctx.session.token }));
    socket.onmessage = ({ data }) => {
      if (this.host !== socket) return;
      const event = JSON.parse(data);
      if (event.t === "lich_windows") {
        heard = true;
        for (const id of this.hosted.keys()) if (!event.open.includes(id)) this.dropHosted(id);
      } else if (event.t === "lich_window") this.showHosted(event);
      else if (event.t === "lich_window_closed") this.dropHosted(event.id);
    };
    // Never answered means a host without this, or a refusal: leave it be.
    socket.onclose = () => {
      if (this.host === socket && heard) this.hostRetry = setTimeout(() => this.watchHost(), 3000);
    };
  }

  showHosted({ id, src, w, h: height }, edits = null) {
    const url = new URL(`/${src}`, location.origin).href;
    if (this.hosted.get(id)?.url === url) return;
    this.dropHosted(id);
    // The host admits the page, which can carry no header, by this cookie.
    document.cookie = `vellum_tui=${encodeURIComponent(this.ctx.session.token)}; path=/l/; SameSite=Strict${location.protocol === "https:" ? "; Secure" : ""}`;
    const phone = this.ctx.device === "mobile" || document.documentElement.dataset.mode === "compact";
    const entry = { id, url, spec: { id, src, w, h: height }, name: "Lich window" };
    const frame = new LichFrame({
      url, phone, size: { w, h: height }, offset: (this.hosted.size % 6) * 26, edits,
      onclose: () => { this.tellHost(id); this.dropHosted(id); },
      onpop: (unsaved) => this.popOut(entry, unsaved),
      ontitle: (name) => { entry.name = name; this.ctx.onwindows?.(); },
    });
    frame.ontuck = () => this.paintScrim();
    Object.assign(entry, { frame, el: frame.el });
    this.hosted.set(id, entry);
    frame.el.addEventListener("pointerdown", () => this.raise(frame.el));
    if (phone) document.activeElement?.blur?.(); // the keyboard would cover it
    document.body.append(frame.el);
    this.raise(frame.el);
    this.ctx.onwindows?.();
    this.paintScrim();
  }

  tellHost(id) {
    if (this.host?.readyState === 1) this.host.send(JSON.stringify({ t: "lich_close", id }));
  }

  /** On a phone the game stays in view above the window; tap it to get there. */
  paintScrim() {
    const sheets = [...this.hosted.values()].filter(({ frame }) => frame?.phone);
    const up = sheets.some(({ frame }) => !frame.tucked);
    document.body.classList.toggle("lich-tucked", sheets.length > 0 && !up);
    if (!up) {
      this.scrim?.remove();
      this.scrim = null;
      this.vitals?.disconnect();
      return;
    }
    if (this.scrim) return;
    const strip = h("span.lich-vitals", { "aria-hidden": "true" });
    this.scrim = h("button.lich-scrim", {
      "aria-label": "Tuck the window away and show the game",
      onclick: () => { for (const { frame } of this.hosted.values()) frame?.tuck(true); },
    }, strip);
    const source = document.getElementById("vitals");
    const copy = () => strip.replaceChildren(...[...(source?.children || [])].map((el) => el.cloneNode(true)));
    copy();
    this.vitals = new MutationObserver(copy);
    if (source) this.vitals.observe(source, { subtree: true, childList: true, attributes: true, characterData: true });
    document.body.append(this.scrim);
  }

  /** Move a window out into a browser window of its own, edits and all. */
  popOut(entry, edits) {
    const { offsetWidth: width, offsetHeight: height } = entry.el;
    const popup = window.open(`./window.html#${entry.id}`, `lumen-lich-${entry.id}`, `popup,width=${width},height=${height}`);
    if (!popup) {
      this.ctx.toast("The browser blocked the window. Allow pop-ups for this page and try again.");
      return;
    }
    const session = this.sessionName();
    window.lumenPopped = (id) => {
      const { popped } = this.hosted.get(Number(id)) || {};
      return popped && {
        id: Number(id), url: popped.url, edits: popped.edits, token: this.ctx.session.token,
        host: `${location.origin.replace(/^http/, "ws")}/ws/${session}/windows`,
        ended: () => popped.ended, back: popped.back,
      };
    };
    entry.frame.remove();
    const popped = { url: entry.url, edits, ended: false, popup };
    const out = { ...entry, frame: null, popped, el: null };
    const watch = setInterval(() => {
      // Shut from the browser's own close button: closed in Lich as well.
      if (!popup.closed || popped.ended) return;
      this.tellHost(entry.id);
      this.dropHosted(entry.id);
    }, 700);
    popped.stop = () => { popped.ended = true; clearInterval(watch); };
    popped.back = (unsaved) => {
      popped.stop();
      this.hosted.delete(entry.id);
      this.showHosted(entry.spec, unsaved);
    };
    this.hosted.set(entry.id, out);
    this.ctx.onwindows?.();
  }

  dropHosted(id) {
    const entry = this.hosted.get(id);
    if (!entry) return;
    this.hosted.delete(id);
    if (entry.popped) {
      entry.popped.stop();
      entry.popped.popup.close();
    } else entry.frame.remove();
    this.paintScrim();
    this.ctx.onwindows?.();
  }

  /** Bring a window to the front, wherever it is. */
  reveal({ frame, popped }) {
    if (popped) popped.popup.focus();
    else {
      frame.tuck(false);
      this.raise(frame.el);
    }
  }

  raise(el) {
    this.top = (this.top || 20) + 1;
    el.style.zIndex = this.top;
  }

  close(page, tell = true) {
    const entry = this.open.get(page);
    if (!entry) return;
    this.open.delete(page);
    this.drafts.dropPage(page);
    entry.el.remove();
    if (tell) this.ctx.session.sendFrame("webui_unsubscribe", { page });
  }

  /**
   * Each connection is a new client to the server: ask for open pages again.
   * The connect request does nothing (and gets no reply) when Vellum is
   * already talking to Lich's window server.
   */
  resubscribe() {
    this.watchHost();
    if (this.ctx.view()?.session?.webui_available) this.ctx.session.sendFrame("webui_connect");
    for (const [page, entry] of this.open) {
      entry.seq = 0;
      this.ctx.session.sendFrame("webui_subscribe", { page });
    }
  }

  receive(event) {
    const { payload } = event;
    if (event.type === "webui_render") {
      const entry = this.open.get(payload.page);
      if (!entry || payload.seq < entry.seq) return;
      Object.assign(entry, { seq: payload.seq, tree: payload.tree });
      this.paint(payload.page);
    } else if (event.type === "webui_closed") {
      this.close(payload.page, false);
    } else if (event.type === "webui_notice") {
      this.ctx.toast(payload.text, payload.level === "error" ? "error" : "");
    }
  }

  paint(page) {
    const { body, tree } = this.open.get(page);
    if (!tree || this.renderer.composing(body)) return;
    this.drafts.retainComponents(page, globalThis.WebuiCore.collectEditableCids(tree));
    this.renderer.rebuild(body, () => body.replaceChildren(this.renderer.node(page, tree)));
  }
}
