/**
 * Every window Lumen can show. A panel is
 * { id, title, icon, slices, create(ctx) -> { el, update(view), tick?(), shown?(), extra? } };
 * `slices` names the session state it draws, so nothing else redraws it.
 */
import { projectInventoryItems } from "../despana/inventory-tree.js";
import { isCommandMacro } from "../despana/macros.js";
import { h, icon, iconButton, emptyNote, renderIfChanged } from "./dom.js";
import { bodyFigure, paintFigure, withoutMinorScars } from "./figure.js";
import { actionIcon, buttonIcon } from "./icons.js";
import { showKey } from "./keys.js";
import { MapView } from "./map-view.js";
import { openMenu } from "./menus.js";
import { EFFECT_KINDS } from "./prefs.js";
import { quickChecklist } from "./quick.js";
import { StreamView, lineNode } from "./story.js";

const STREAM_ICONS = {
  main: "scroll", thoughts: "thought", speech: "speech", talk: "speech", whisper: "speech",
  announcements: "star", death: "skull", logons: "door", loot: "coins", combat: "sword",
  bounty: "target", society: "people", familiar: "eye", worldEvents: "spark",
};

export const STANCES = ["offensive", "advance", "forward", "neutral", "guarded", "defensive"];

const EXIT_NAMES = {
  n: "north", ne: "northeast", e: "east", se: "southeast", s: "south", sw: "southwest",
  w: "west", nw: "northwest", up: "up", down: "down", out: "out",
};

export function clock(seconds) {
  const s = Math.max(0, Math.floor(seconds));
  const [hours, minutes, rest] = [Math.floor(s / 3600), Math.floor((s % 3600) / 60), s % 60];
  if (hours) return `${hours}:${String(minutes).padStart(2, "0")}h`;
  return `${minutes}:${String(rest).padStart(2, "0")}`;
}

function meter(label, percent, text, tone = "") {
  return h("div.meter", { class: tone, style: { "--fill": `${Math.max(0, Math.min(100, percent))}%` } },
    h("span", null, label), h("b", null, text));
}

function entityLink(entity) {
  const node = h("span.link", { role: "link", tabindex: "0" }, entity.label || entity.noun);
  node._link = { exist_id: entity.id, noun: entity.noun, text: entity.label || entity.noun, coord: null };
  return node;
}

/** Total experience at which a character is capped. */
export const EXP_CAP = 7572500;

/** Rounded down, so 100% means capped. */
export const percentOfCap = (total) => `${(Math.floor((total / EXP_CAP) * 10000 + 1e-6) / 100).toFixed(2)}%`;

// ---- Stance ----------------------------------------------------------------

function stanceBar(ctx) {
  const stops = STANCES.map((name) => h("button", {
    title: name, "aria-label": `Stance: ${name}`, onclick: () => ctx.send(`stance ${name}`),
  }));
  const label = h("b");
  const el = h("div.stance", null,
    h("div.stance-label", null, h("span", null, "Stance"), label),
    h("div.stance-track", null, stops));
  return {
    el,
    update(view) {
      const value = view.charInfo.gauges.stance?.value;
      const at = value === undefined ? -1 : Math.round((value / 100) * (STANCES.length - 1));
      label.textContent = at < 0 ? "unknown" : `${STANCES[at]} · ${value}%`;
      stops.forEach((stop, index) => stop.setAttribute("aria-pressed", String(index === at)));
    },
  };
}

// ---- Character -------------------------------------------------------------

const character = {
  id: "character", title: "Character", icon: "person",
  slices: ["hands", "preparedSpell", "charInfo", "character", "session"],
  menu: ({ prefs }) => [{
    label: "Experience as percent of cap", icon: "star", checked: prefs.get("expOfCap"), keep: true,
    run: () => prefs.set({ expOfCap: !prefs.get("expOfCap") }),
  }],
  create(ctx) {
    // The stance keeps its own node, so a redraw never swallows a click on it.
    const [who, gauges, stance] = [h("div"), h("div"), stanceBar(ctx)];
    return {
      el: h("div.pad.character", null, who, stance.el, gauges),
      update(view) {
        stance.update(view);
        const info = view.charInfo;
        const ofCap = ctx.prefs.get("expOfCap");
        renderIfChanged(who, [view.hands, view.preparedSpell, info.profession, info.level, view.character], () => {
          const held = (item) => (item && item !== "Empty" ? h("b", null, item) : h("i", null, "empty"));
          const spell = view.preparedSpell && view.preparedSpell !== "None" ? view.preparedSpell : null;
          return [
            h("div.identity", null,
              h("strong", null, view.character || "—"),
              h("span", null, [info.profession, info.level && `Level ${info.level}`].filter(Boolean).join(" · "))),
            h("dl.hands", null,
              h("dt", null, icon("hand"), "Right"), h("dd", null, held(view.hands.right)),
              h("dt.flip", null, icon("hand"), "Left"), h("dd", null, held(view.hands.left)),
              h("dt", null, icon("spark"), "Spell"), h("dd", null, spell ? h("b.spell", null, spell) : h("i", null, "none"))),
          ];
        });
        renderIfChanged(gauges, [info, ofCap], () => {
          const { mind, encumbrance, fieldExp } = info.gauges;
          const facts = info.experience.map((line) => /^([^:]+):\s*(.+)$/.exec(line)).filter(Boolean)
            .filter(([, key]) => !(ofCap ? /^(mind|level|field|next level)/i : /^(mind|level|field)/i).test(key));
          return [
            mind ? meter("Mind", mind.value, mind.text || `${mind.value}%`, mind.value >= 90 ? "warn" : "mind") : null,
            fieldExp ? meter("Field exp", (fieldExp.value / fieldExp.max) * 100,
              `${fieldExp.value.toLocaleString()} / ${fieldExp.max.toLocaleString()}`, "gold") : null,
            encumbrance ? meter("Load", encumbrance.value, encumbrance.text || `${encumbrance.value}%`,
              encumbrance.value >= 50 ? "warn" : "") : null,
            ofCap || facts.length ? h("dl.facts", null, ofCap ? [
              h("dt", null, "Experience cap"),
              h("dd", { title: info.totalExp === null ? "The game hasn't said yet" : `${info.totalExp.toLocaleString()} of ${EXP_CAP.toLocaleString()} total experience` },
                info.totalExp === null ? "—" : percentOfCap(info.totalExp)),
            ] : null, facts.map(([, key, value]) => [
              h("dt", null, key), h("dd", null, value.replace(/ until next level$/, " exp")),
            ])) : null,
          ].filter(Boolean);
        });
      },
    };
  },
};

// ---- Effects ---------------------------------------------------------------

const EFFECT_TITLES = Object.fromEntries(EFFECT_KINDS.map(({ id, name }) => [id, name]));

/** What a setting puts in order, with buttons to move each up or down. */
export function orderControl(prefs, key, titles) {
  const host = h("div.order");
  const paint = () => {
    const order = prefs.get(key);
    const move = (from, to) => {
      const next = [...order];
      next.splice(to, 0, ...next.splice(from, 1));
      prefs.set({ [key]: next });
      paint();
    };
    host.replaceChildren(...order.map((kind, at) => h("div.order-row", null,
      h("span", null, titles[kind]),
      iconButton("chevron", `Move ${titles[kind]} up`, () => move(at, at - 1), { class: "up", disabled: at === 0 }),
      iconButton("chevron", `Move ${titles[kind]} down`, () => move(at, at + 1), { disabled: at === order.length - 1 }))));
  };
  paint();
  return host;
}

const effects = {
  id: "effects", title: "Effects", icon: "hourglass", slices: ["effects"],
  menu: (ctx) => [{ label: "Order", icon: "layers", items: [{ node: () => orderControl(ctx.prefs, "effectsOrder", EFFECT_TITLES) }] }],
  create(ctx) {
    const el = h("div.pad.effects");
    let timed = [];
    const tick = () => {
      for (const { node, expiresAt } of timed) {
        const left = expiresAt - ctx.serverNow();
        node.textContent = clock(left);
        node.closest(".effect").classList.toggle("ending", left < 30);
      }
    };
    return {
      el, tick,
      update(view) {
        timed = [];
        const seen = new Set();
        const sections = view.effects.map(({ category, effects: list }) => {
          const rows = list.filter((effect) => {
            const fresh = !seen.has(effect.text);
            seen.add(effect.text);
            return fresh;
          }).map((effect) => {
            const time = h("time", null, effect.time);
            if (effect.expiresAt) timed.push({ node: time, expiresAt: effect.expiresAt });
            return h("div.effect", { style: { "--fill": `${Math.min(100, effect.value)}%`, "--tone": effect.barColor } },
              h("span", null, effect.text || effect.id), time);
          });
          return rows.length ? h("section", { dataset: { kind: category } },
            h("h3", null, EFFECT_TITLES[category] || category), rows) : null;
        }).filter(Boolean);
        const order = ctx.prefs.get("effectsOrder");
        sections.sort((a, b) => order.indexOf(a.dataset.kind) - order.indexOf(b.dataset.kind));
        el.replaceChildren(...(sections.length ? sections : [emptyNote("No spells or effects")]));
        tick();
      },
    };
  },
};

// ---- Injuries --------------------------------------------------------------

const injuries = {
  id: "injuries", title: "Injuries", icon: "bandage", slices: ["injuries", "charInfo"],
  menu: (ctx) => [{
    label: "Hide rank 1 scars", icon: "bandage", checked: ctx.prefs.get("hideMinorScars"), keep: true,
    run: () => ctx.prefs.set({ hideMinorScars: !ctx.prefs.get("hideMinorScars") }),
  }, {
    label: "Visceral wounds", icon: "heart", checked: ctx.prefs.get("woundMarkers") === "visceral", keep: true,
    run: () => ctx.prefs.set({ woundMarkers: ctx.prefs.get("woundMarkers") === "visceral" ? "classic" : "visceral" }),
  }, ctx.device === "mobile" ? null : { label: "Choose the doll…", icon: "person", run: () => ctx.openDialog("doll") }],
  create(ctx) {
    const figure = bodyFigure();
    return {
      el: h("div.pad.injuries", null, figure,
        ctx.device === "mobile" ? null : iconButton("gear", "Choose the doll", () => ctx.openDialog("doll"), { class: "doll-gear" })),
      update(view) {
        figure.classList.toggle("visceral", ctx.prefs.get("woundMarkers") === "visceral");
        paintFigure(figure, ctx.prefs.get("hideMinorScars") ? withoutMinorScars(view.injuries) : view.injuries, ctx.dolls.current());
      },
    };
  },
};

// ---- Room and foes -----------------------------------------------------------

const room = {
  id: "room", title: "Room", icon: "door", slices: ["room", "entities"],
  create(ctx) {
    const el = h("div.pad.room");
    return {
      el,
      update(view) {
        renderIfChanged(el, [view.room, view.entities, ctx.prefs.surface], () => {
          const { creatures, players, objects } = view.entities;
          const group = (label, className, entries) => (entries.length ? h("p.also", { class: className },
            h("span.tag", null, label), entries.map((entry, i) => [i ? ", " : "", entityLink({ ...entry, label: entry.name || entry.label })])) : null);
          return [
            view.room.name ? h("h2", null, view.room.name) : emptyNote("No room yet"),
            h("div.prose", null, view.room.description.map((line) => lineNode(line, ctx, { focusable: true }))),
            group("Creatures", "creatures", creatures),
            group("Players", "players", players),
            group("Here", "", objects),
            view.room.exits.length ? h("div.exits", null, view.room.exits.map((exit) => h("button.chip", {
              onclick: () => ctx.send(exit),
            }, EXIT_NAMES[exit] || exit))) : null,
          ].filter(Boolean);
        });
      },
    };
  },
};

const foes = {
  id: "foes", title: "Foes", icon: "sword", slices: ["targets"],
  badge: (view) => view.targets.length,
  create() {
    const el = h("div.pad.foes");
    return {
      el,
      update(view) {
        renderIfChanged(el, view.targets, () => (view.targets.length ? view.targets.map((target) => {
          const noun = target.noun || target.name.split(" ").at(-1);
          const full = [target.name, target.health === null ? "" : `${target.health}% health`, ...target.statuses].filter(Boolean);
          return h("div.foe", {
            class: target.current ? "current" : null, title: full.join(", "),
            style: { "--fill": target.health === null ? null : `${target.health}%` },
          },
            entityLink({ id: target.id, noun, label: noun }),
            target.tags.length ? h("span.tags", null, `[${target.tags.join(",")}]`) : null);
        }) : emptyNote("No foes.")));
      },
    };
  },
};

// ---- Actions: macro tiles ---------------------------------------------------

export function runMacro(button, ctx, anchor) {
  const type = (command) => {
    const send = /\r$/.test(command || "");
    ctx.insert((command || "").replace(/\r$/, ""), send);
  };
  if (button.options?.length) {
    openMenu(anchor, button.options.map((option) => ({
      label: option.label,
      icon: actionIcon(option.label, option.command),
      run: () => {
        if (option.insert) type(option.command);
        else if (!option.confirm || confirm(`Run “${option.label}”?`)) ctx.dispatch({ kind: "macro", id: option.id, label: option.label });
      },
    })), { title: button.label });
  } else if (button.client) {
    ctx.clientAction(button.client);
  } else if (button.insert) {
    type(button.command);
  } else if (isCommandMacro(button)) {
    const entry = ctx.macros.entries.find((candidate) => candidate.button.id === button.id);
    if (entry) ctx.macros.activate(entry);
  }
}

export function macroGroups(view) {
  const groups = (view.macros?.groups || []).map(({ name, buttons }) => ({ name, buttons: buttons || [] }));
  const floating = view.macros?.floating || [];
  if (floating.length) groups.push({ name: "Floating", buttons: floating });
  return groups;
}

function currentGroup(view, ctx) {
  const groups = macroGroups(view);
  return { groups, group: groups.find(({ name }) => name === ctx.prefs.get("macroGroup")) || groups[0] || null };
}

export function pickGroup(anchor, ctx) {
  const { groups, group } = currentGroup(ctx.view(), ctx);
  openMenu(anchor, [
    ...groups.map(({ name }) => ({
      label: name, checked: name === group?.name, run: () => ctx.prefs.set({ macroGroup: name }),
    })),
    ...(ctx.device === "mobile" ? [] : [
      { separator: true },
      { label: "Edit actions…", icon: "gear", run: () => ctx.openDialog("macros") },
    ]),
  ], { title: "Action set" });
}

const actions = {
  id: "actions", title: "Actions", icon: "bolt", slices: ["macros"],
  create(ctx) {
    const groupButton = h("button.pulldown", { onclick: () => pickGroup(groupButton, ctx) });
    const tiles = h("div.tiles");
    const edit = h("button.pulldown", { title: "Add or edit actions", onclick: () => ctx.openDialog("macros") }, icon("plus"), "Edit");
    return {
      el: h("div.pad.actions", null, h("div.pulldowns", null, groupButton, ctx.device === "mobile" ? null : edit), tiles),
      update(view) {
        const { group } = currentGroup(view, ctx);
        renderIfChanged(tiles, [group, "tiles"], () => {
          groupButton.replaceChildren(group?.name || "Actions", icon("chevron"));
          return (group?.buttons || []).map((button) => {
            const tile = h("button.tile", {
              title: [button.command?.replace(/\r/g, " ⏎ "), showKey(button.hotkey)].filter(Boolean).join("  ·  ") || button.label,
              style: { "--tone": button.color },
              onclick: () => runMacro(button, ctx, tile),
            }, icon(buttonIcon(button)), h("span", null, button.label),
            button.hotkey ? h("kbd", null, showKey(button.hotkey)) : null);
            return tile;
          });
        });
      },
    };
  },
};

// ---- Inventory, tasks, spells -------------------------------------------------

const inventory = {
  id: "inventory", title: "Inventory", icon: "bag", slices: ["inventory", "inventoryTree"],
  create(ctx) {
    const open = new Set();
    const body = h("div.items");
    const itemNode = (item) => {
      const label = h("span.link", { role: "link", tabindex: "0" }, item.name);
      label._link = item.linkData;
      const state = item.locked ? "locked" : item.closed ? "closed" : null;
      const row = [label, state ? h("small", null, state) : null];
      if (!item.children.length) return h("div.item", null, row);
      return h("details.item", {
        open: open.has(item.id),
        ontoggle: (event) => { if (event.target.open) open.add(item.id); else open.delete(item.id); },
      }, h("summary", null, row, h("span.count", null, String(item.children.length))), item.children.map(itemNode));
    };
    return {
      el: h("div.pad.inventory", null,
        h("div.toolbar", null, h("button.chip", { onclick: () => ctx.send(".invsync") }, icon("refresh"), "Look inside")),
        body),
      update(view) {
        const tree = projectInventoryItems({ inventoryTree: view.inventoryTree });
        if (tree.available && tree.roots.length) {
          body.replaceChildren(...tree.roots.map(itemNode));
        } else {
          body.replaceChildren(...(view.inventory.length
            ? view.inventory.map((line) => lineNode(line, ctx, { focusable: true }))
            : [emptyNote("Nothing carried yet")]));
        }
      },
    };
  },
};

const tasks = {
  id: "tasks", title: "Tasks", icon: "target", slices: ["objectives", "charInfo"],
  create(ctx) {
    const el = h("div.pad.tasks");
    return {
      el,
      update(view) {
        renderIfChanged(el, [view.objectives, view.charInfo.bounty, view.charInfo.society], () => {
          const card = (title, lines) => (lines.length ? h("article.card", null, h("h3", null, title), lines.map((line) => h("p", null, line))) : null);
          return [
            card("Bounty", view.charInfo.bounty),
            card("Society", view.charInfo.society),
            ...view.objectives.objectives.map((task) => h("article.card", null,
              h("h3", null, task.name || task.kind),
              h("small", null, [task.state, task.location, task.cadence].filter(Boolean).join(" · ")),
              h("p", null, task.description),
              h("div.row", null,
                task.rewards.map((reward) => h("span.chip", null, `${reward.amount.toLocaleString()} ${reward.rewardType}`)),
                task.actions.filter((action) => action.command).map((action) => h("button.chip.primary", {
                  onclick: () => ctx.send(action.command),
                }, action.actionType || "do"))))),
          ].filter(Boolean);
        }) && !el.childElementCount && el.append(emptyNote("No tasks"));
      },
    };
  },
};

const spells = {
  id: "spells", title: "Spells", icon: "book", slices: ["spellbook"],
  create(ctx) {
    const el = h("div.pad.spells");
    return {
      el,
      update(view) {
        el.replaceChildren(...(view.spellbook.length
          ? view.spellbook.map((line) => lineNode(line, ctx, { focusable: true }))
          : [emptyNote("No spells known")]));
      },
    };
  },
};

const map = {
  id: "map", title: "Map", icon: "map", slices: ["mapScene", "mapState"],
  create(ctx) {
    return new MapView(ctx);
  },
};

/** The phone's left drawer: press an action, or choose which ones float. */
const quick = {
  id: "quick", title: "Quick buttons", icon: "bolt", slices: ["macros"],
  create(ctx) {
    const list = h("div.quick-list");
    const place = h("button.button", { onclick: () => ctx.phone.arrange(true) }, "Move them around");
    return {
      el: h("div.pad.quick-panel", null,
        h("p.lead-note", null, "Tick the actions you want floating over the story."), list,
        h("div.row", null, place)),
      update() {
        list.replaceChildren(...quickChecklist(ctx, () => { place.disabled = !ctx.phone.buttons().length; }));
        place.disabled = !ctx.phone.buttons().length;
      },
    };
  },
};

export const PANELS = Object.freeze([character, effects, injuries, room, foes, actions, inventory, tasks, spells, map]);

/** Describe any panel id, including streams. Unknown ids give null. */
export function describePanel(id, ctx) {
  if (id.startsWith("stream:")) {
    const stream = id.slice(7);
    return {
      id, stream, title: ctx.streamLabel(stream), icon: STREAM_ICONS[stream] || "speech",
      slices: [`stream:${stream}`],
      create: () => {
        const view = new StreamView(stream, ctx);
        view.shown = () => view.settle();
        return view;
      },
    };
  }
  return id === "quick" ? quick : PANELS.find((panel) => panel.id === id) || null;
}
