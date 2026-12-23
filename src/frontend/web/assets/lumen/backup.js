/** Settings > Backup: everything Lumen saves, as a file, and back again. */
import { macroEntries } from "../despana/macros.js";
import { patchBetween } from "./config.js";
import { h, icon } from "./dom.js";
import { actionData } from "./keys-page.js";
import { sameAction } from "./quick.js";

const APP = "vellum-lumen";
const VERSION = 1;
const isObject = (value) => value !== null && typeof value === "object" && !Array.isArray(value);
const macroForm = ({ group, button }) => {
  const { original, ...data } = actionData({ group, button }, {});
  return data;
};

/** `layout` is what is on screen: windows never moved aren't saved anywhere. */
export function makeBackup({ config, macros, layout, now = new Date() }) {
  return {
    app: APP, version: VERSION, saved: now.toISOString(), character: config.characterName,
    everyone: config.get("global"), own: { ...config.get("character"), layout }, actions: macroEntries(macros).map(macroForm),
  };
}

/** Check a file's text. Throws with something to tell the player. */
export function readBackup(text) {
  let file;
  try {
    file = JSON.parse(text);
  } catch {
    throw new Error("That isn't a JSON file.");
  }
  if (!isObject(file) || file.app !== APP) throw new Error("That file isn't a Lumen backup.");
  if (file.version > VERSION) throw new Error("That backup is from a newer Lumen.");
  for (const part of ["everyone", "own"]) if (file[part] !== undefined && !isObject(file[part])) throw new Error("That backup is damaged.");
  const actions = (Array.isArray(file.actions) ? file.actions : []).filter((entry) => isObject(entry) && typeof entry.label === "string" && entry.label.trim());
  return { ...file, actions };
}

/** The saves that bring back a file's actions. Others are left alone. */
export function actionsToRestore(actions, macros) {
  const now = macroEntries(macros);
  return actions.flatMap((saved) => {
    const existing = now.find(({ group, button }) => sameAction(saved, { group, label: button.label }));
    if (existing && JSON.stringify(macroForm(existing)) === JSON.stringify(saved)) return [];
    return [{ ...saved, original: existing ? { group: existing.group, label: saved.label } : null }];
  });
}

export function backupPage(body, ctx) {
  const { config } = ctx;
  const status = h("p.form-status", { role: "status" });
  const say = (text, error = false) => {
    status.textContent = text;
    status.classList.toggle("error", error);
  };
  const save = () => {
    if (!config.characterName) {
      say("The settings haven't arrived yet. Try again in a moment.", true);
      return;
    }
    const backup = makeBackup({ config, macros: ctx.view()?.macros, layout: ctx.workspace.layout });
    const url = URL.createObjectURL(new Blob([JSON.stringify(backup, null, 2)], { type: "application/json" }));
    const day = new Date().toLocaleDateString("sv");
    h("a", { href: url, download: `lumen-${backup.character}-${day}.json` }).click();
    setTimeout(() => URL.revokeObjectURL(url), 10000);
    say("Saved to your downloads.");
  };
  const restore = async (file) => {
    if (!file) return;
    try {
      const backup = readBackup(await file.text());
      if (!config.characterName) throw new Error("The settings haven't arrived yet. Try again in a moment.");
      const from = backup.character && backup.character !== config.characterName ? ` It was made on ${backup.character}.` : "";
      if (!confirm(`Replace the settings everyone shares, and ${config.characterName}'s own, with this backup?${from}`)) return;
      for (const [scope, part] of [["global", backup.everyone], ["character", backup.own]]) {
        const patch = part ? patchBetween(config.get(scope), part) : {};
        if (Object.keys(patch).length) config.patch(scope, patch);
      }
      const actions = actionsToRestore(backup.actions, ctx.view()?.macros);
      for (const data of actions) ctx.dispatch({ kind: "macro-save", data });
      await config.flush();
      for (const listener of config.listeners) listener();
      say(`Restored${actions.length ? `, with ${actions.length} ${actions.length === 1 ? "action" : "actions"}` : ""}.`);
    } catch (error) {
      say(error.message, true);
    }
  };
  const picker = h("input", { type: "file", accept: ".json,application/json", hidden: true, onchange: () => {
    restore(picker.files[0]);
    picker.value = "";
  } });
  body.append(
    h("p.lead-note", null, `One file with everything set in Lumen: themes, fonts, text sizes, keybinds, and ${ctx.view()?.character || "this character"}'s windows, doll, phone tabs, quick buttons and actions.`),
    h("div.row", null, h("button.button.primary", { onclick: save }, icon("arrow", "down"), "Save to a file"),
      h("button.button", { onclick: () => picker.click() }, icon("arrow"), "Load from a file…"), picker),
    status,
    h("p.lead-note.spaced", null, "Each character has their own windows and actions, so save one for each. Loading a file on another character gives them the same windows and actions; actions not in the file stay. Highlights and game settings aren't included."),
  );
}
