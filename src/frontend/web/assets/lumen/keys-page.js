/** Settings > Keybinds, and the control that listens for a key. */
import { isCommandMacro, macroEntries, rawHotkey } from "../despana/macros.js";
import { emptyNote, h, icon, iconButton } from "./dom.js";
import { buttonIcon } from "./icons.js";
import { KEY_COMMANDS, boundTo, keyOf, showKey, whyNot } from "./keys.js";

/**
 * A button that shows a key and, when pressed, waits for a new one.
 * `check` may name a reason to refuse it; `onpick` gets the key, or "".
 */
export function keyField({ key, label, check, onpick }) {
  let value = key || "";
  let stop = null;
  const note = h("small.error", { role: "alert" });
  const button = h("button.key", { "aria-label": `Key for ${label}`, onclick: () => (stop ? stop() : listen()) });
  const clear = iconButton("close", `Remove the key for ${label}`, () => { stop?.(); pick(""); });
  const paint = () => {
    button.textContent = stop ? "Press a key…" : showKey(value) || "None";
    button.classList.toggle("listening", Boolean(stop));
    button.classList.toggle("none", !stop && !value);
    clear.style.visibility = value && !stop ? "" : "hidden";
  };
  const pick = (next) => {
    value = next;
    note.textContent = "";
    paint();
    onpick(next);
  };
  const listen = () => {
    note.textContent = "";
    const hear = (event) => {
      event.preventDefault();
      event.stopImmediatePropagation();
      if (["Control", "Alt", "Shift", "Meta", "AltGraph", "CapsLock", "Fn"].includes(event.key)) return;
      stop();
      if (event.key === "Escape") return;
      if (/^(Backspace|Delete)$/.test(event.key) && !event.ctrlKey && !event.altKey && !event.metaKey) {
        pick("");
        return;
      }
      const heard = rawHotkey(event);
      const problem = heard ? check(heard) : "That key can't be used.";
      if (problem) note.textContent = `${heard ? `${showKey(heard)}: ` : ""}${problem}`;
      else pick(heard);
    };
    const away = (event) => { if (event.target !== button) stop(); };
    stop = () => {
      removeEventListener("keydown", hear, true);
      removeEventListener("pointerdown", away, true);
      removeEventListener("blur", stop);
      stop = null;
      paint();
    };
    addEventListener("keydown", hear, true);
    addEventListener("pointerdown", away, true);
    addEventListener("blur", stop);
    paint();
  };
  paint();
  return h("div.key-field", null, h("div", null, button, clear), note);
}

/** The reason a key can't go to something: off limits, or in use elsewhere. */
export function keyProblem(ctx, key, { id = null, button = null, command = null } = {}) {
  const refused = whyNot(key);
  if (refused) return refused;
  const { prefs } = ctx;
  const bound = boundTo(key, { keys: prefs.get("keys"), keyCommands: prefs.get("keyCommands") });
  if (bound && !(bound.id ? bound.id === id : bound.command === command)) return `Already used for “${bound.name}”.`;
  const action = ctx.macros.bindings.get(key)?.button;
  return action && action.id !== button?.id ? `Already used by the action “${action.label}”.` : "";
}

/** Everything the host wants to hear about an action, with some of it changed. */
export function actionData({ group, button }, changes) {
  return {
    group, label: button.label, hotkey: button.hotkey || null, command: button.command || "", color: button.color || null,
    icon: button.icon || null, confirm: Boolean(button.confirm), insert: Boolean(button.insert), client: button.client || null,
    options: button.options || [], original: { group, label: button.label }, ...changes,
  };
}

export function keysPage(body, ctx) {
  const { prefs } = ctx;
  const own = h("div");
  const sent = h("div");
  /** Rows being filled in, not saved until they have a key and a command. */
  let rows = prefs.get("keyCommands").map((entry) => ({ ...entry }));

  const paintOwn = () => own.replaceChildren(...KEY_COMMANDS.map(({ id, name, key: usual }) => {
    const saved = prefs.get("keys");
    const now = keyOf(id, saved);
    const set = (key) => { prefs.set({ keys: { ...prefs.get("keys"), [id]: key } }); paintOwn(); };
    return h("div.key-row", null, h("span", null, name),
      now === usual ? null : h("button.button", { onclick: () => {
        const problem = usual && keyProblem(ctx, usual, { id });
        if (problem) ctx.toast(`${showKey(usual)}: ${problem}`, "error");
        else set(null);
      } }, usual ? `Back to ${showKey(usual)}` : "Reset"),
      keyField({ key: now, label: name, check: (key) => keyProblem(ctx, key, { id }), onpick: set }));
  }));

  const saveSent = () => prefs.set({ keyCommands: rows.filter(({ key, command }) => key && command.trim()) });
  const paintSent = () => sent.replaceChildren(...rows.map((row) => h("div.key-row", null,
    h("input", {
      type: "text", value: row.command, placeholder: "stance defensive, ;go2 bank…", "aria-label": "Command", spellcheck: false, autocapitalize: "off",
      onchange: (event) => { row.command = event.target.value; saveSent(); },
    }),
    keyField({
      key: row.key, label: row.command || "this command",
      check: (key) => (rows.some((other) => other !== row && other.key === key)
        ? "Already used for another command here." : keyProblem(ctx, key, { command: row.command.trim() })),
      onpick: (key) => { row.key = key; saveSent(); },
    }),
    iconButton("minus", "Delete this command", () => { rows = rows.filter((other) => other !== row); saveSent(); paintSent(); }))),
  h("button.button", { onclick: () => {
    rows.push({ key: "", command: "" });
    paintSent();
    [...sent.querySelectorAll("input")].at(-1).focus();
  } }, icon("plus"), "Add a command"));

  const actions = macroEntries(ctx.view()?.macros).filter(({ button }) => button.editable && isCommandMacro(button));
  const actionRow = (entry) => {
    const { button } = entry;
    return h("div.key-row", null, icon(buttonIcon(button)), h("span", null, button.label), h("small", null, entry.group || "Floating"),
      keyField({
        key: button.hotkey, label: button.label,
        check: (key) => keyProblem(ctx, key, { button }),
        onpick: (key) => {
          try {
            ctx.dispatch({ kind: "macro-save", data: actionData(entry, { hotkey: key || null }) });
            button.hotkey = key;
          } catch (error) {
            ctx.toast(error.message, "error");
          }
        },
      }));
  };

  paintOwn();
  paintSent();
  body.append(
    h("p.lead-note", null, "Click a key, then press the new one. Backspace removes it and Escape cancels. Keys that macOS, Linux or the browser need are refused."),
    h("h3", null, "Lumen"), own,
    h("p.lead-note", null, `${showKey(/Mac|iP/.test(navigator.platform) ? "meta+k" : "ctrl+k")} always searches everything.`),
    h("h3", null, "Game commands"), h("p.lead-note", null, "Keys that send a command, for all your characters."), sent,
    h("h3", null, "Actions"), h("p.lead-note", null, "Keys for the buttons in the Actions window. These belong to this character."),
    ...(actions.length ? actions.map((entry) => actionRow({ ...entry, button: { ...entry.button } })) : [emptyNote("No actions yet")]),
  );
}
