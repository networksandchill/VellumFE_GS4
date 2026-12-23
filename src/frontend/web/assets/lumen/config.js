/**
 * Settings shared by every browser, kept on the host.
 *
 * `global` applies to all characters, `character` to this one. Changes are
 * JSON merge patches: applied here at once, sent a moment later, and laid
 * over whatever the host announces until it confirms them.
 */

const SAVE_DELAY_MS = 500;
const RETRY_MS = 5000;

const isObject = (value) => value !== null && typeof value === "object" && !Array.isArray(value);

/** RFC 7386, without touching either argument. Null deletes. */
export function mergePatch(target, patch) {
  if (!isObject(patch)) return patch;
  const result = isObject(target) ? { ...target } : {};
  for (const [key, value] of Object.entries(patch)) {
    if (value === null) delete result[key];
    else result[key] = mergePatch(result[key], value);
  }
  return result;
}

/** Combine two patches into one that has the effect of both, in order. */
export function joinPatches(first, second) {
  if (!isObject(first) || !isObject(second)) return second;
  const result = { ...first };
  for (const [key, value] of Object.entries(second)) {
    result[key] = key in result ? joinPatches(result[key], value) : value;
  }
  return result;
}

/** The patch that turns one document into another. */
export function patchBetween(from, to) {
  const patch = {};
  for (const key of Object.keys(from)) if (!(key in to)) patch[key] = null;
  for (const [key, value] of Object.entries(to)) {
    if (isObject(value) && isObject(from[key])) {
      const inner = patchBetween(from[key], value);
      if (Object.keys(inner).length) patch[key] = inner;
    } else if (JSON.stringify(value) !== JSON.stringify(from[key])) patch[key] = value;
  }
  return patch;
}

const same = (a, b) => (a || "").toLowerCase() === (b || "").toLowerCase();

export class SharedConfig {
  constructor(request) {
    this.request = request;
    this.base = { global: {}, character: {} };
    this.waiting = { global: null, character: null };
    this.sending = { global: null, character: null };
    this.loaded = false;
    this.characterName = null;
    this.listeners = new Set();
    /** Called when the host turns a change down. */
    this.onrefused = null;
  }

  get(scope) {
    let value = this.base[scope];
    for (const patch of [this.sending[scope], this.waiting[scope]]) if (patch) value = mergePatch(value, patch);
    return value;
  }

  /** Ask the host for everything. Also picks up other sessions' changes. */
  async load() {
    this.receive(await this.request("lumen_config_get"));
  }

  /** Are these the settings of the character being played? */
  isFor(name) {
    return this.loaded && Boolean(name) && same(this.characterName, name);
  }

  /** A reply or an announcement from the host. */
  receive(payload) {
    this.base = { global: payload.global || {}, character: payload.character || {} };
    this.characterName = payload.character_name || null;
    this.loaded = true;
    for (const listener of this.listeners) listener();
  }

  /**
   * Until the host has said whose settings these are, what is on screen is
   * only the defaults; saving them would replace the player's own.
   */
  canSave(scope) {
    return scope === "global" ? this.loaded : Boolean(this.characterName);
  }

  patch(scope, change) {
    if (!this.canSave(scope)) return;
    this.waiting[scope] = this.waiting[scope] ? joinPatches(this.waiting[scope], change) : change;
    clearTimeout(this.timer);
    this.timer = setTimeout(() => this.flush(), SAVE_DELAY_MS);
  }

  /** Send what is waiting. One save per scope is in flight at a time. */
  async flush() {
    clearTimeout(this.timer);
    for (const scope of ["global", "character"]) {
      const patch = this.waiting[scope];
      if (!patch || this.sending[scope]) continue;
      this.sending[scope] = patch;
      this.waiting[scope] = null;
      try {
        const reply = await this.request("lumen_config_put", { scope, patch });
        this.sending[scope] = null;
        this.receive(reply);
      } catch (error) {
        if (error.refused) {
          // Sending it again would fail the same way.
          this.sending[scope] = null;
          this.onrefused?.(error);
          for (const listener of this.listeners) listener();
          continue;
        }
        // Offline, most likely. Keep the change and try again.
        this.waiting[scope] = this.waiting[scope] ? joinPatches(patch, this.waiting[scope]) : patch;
        this.sending[scope] = null;
        this.timer = setTimeout(() => this.flush(), RETRY_MS);
        continue;
      }
      if (this.waiting[scope]) this.timer = setTimeout(() => this.flush(), SAVE_DELAY_MS);
    }
  }
}
