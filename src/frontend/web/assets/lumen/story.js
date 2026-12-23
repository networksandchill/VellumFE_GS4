/** Rendering of game text: styled lines and the scrolling stream view. */
import { h, icon } from "./dom.js";
import { TableBlock, classifyLine, looksTabular, lineText, parseRoomTitle, readableColor } from "./streams.js";

const MAX_LINES = 1200;
/** Lines kept while the reader is scrolled back, before old ones go anyway. */
const MAX_LINES_READING = 4000;
const NEAR_BOTTOM = 48;

const colorCache = new Map();

function readable(hex, surface, minimum) {
  const key = `${hex}|${surface}|${minimum}`;
  let color = colorCache.get(key);
  if (!color) {
    color = readableColor(hex, surface, minimum);
    colorCache.set(key, color);
  }
  return color;
}

export function segmentNode(segment, ctx, { focusable = false, plain = false, surface = ctx.prefs.surface } = {}) {
  const link = segment.link_data;
  const node = h(link?.exist_id ? "span.link" : "span");
  if (segment.custom_emoji) {
    node.append(h("img.emoji", { src: ctx.assetUrl(`emoji/${encodeURIComponent(segment.custom_emoji)}`), alt: segment.text }));
  } else if (segment.inline_image?.name) {
    node.append(h("img.inline-image", {
      src: ctx.assetUrl(`image/${encodeURIComponent(segment.inline_image.name)}`), alt: segment.text, loading: "lazy",
    }));
  } else {
    node.textContent = segment.text;
  }
  if (segment.fg && !plain) node.style.color = readable(segment.fg, segment.bg || surface, ctx.prefs.contrast(link?.exist_id));
  if (segment.bg && !plain) node.style.backgroundColor = segment.bg;
  if (segment.bold || segment.span_type === "Monsterbold") node.classList.add("bold");
  if (segment.span_type === "Monsterbold") node.classList.add("monster");
  if (link?.exist_id) {
    node._link = link;
    node.setAttribute("role", "link");
    node.tabIndex = focusable ? 0 : -1;
  }
  return node;
}

/** One line of game text. `focusable` makes its links tab stops. */
export function lineNode(line, ctx, { focusable = false, story = false, surface } = {}) {
  const kind = story ? classifyLine(line) : "text";
  const segments = line?.segments || [];
  if (kind === "room") {
    const title = parseRoomTitle(lineText(line));
    if (title) {
      return h("div.line.room-title", null,
        h("span", null, title.name, title.lich || title.uid ? h("small", null, ` ${title.lich || title.uid}`) : null));
    }
  }
  const node = h("div.line");
  if (kind !== "text") node.classList.add(kind);
  if (kind === "echo") {
    node.append(h("span.echo-mark", { "aria-hidden": "true" }, "›"),
      segments.slice(1).map((segment) => segment.text).join("").trim().replace(/\r/g, " · "));
    return node;
  }
  if (looksTabular(lineText(line), segments.some((segment) => segment.mono))) node.classList.add("table");
  // A script's command can arrive while the room title's colours are still on.
  for (const segment of segments) if (segment.text) node.append(segmentNode(segment, ctx, { focusable, plain: kind === "script", surface }));
  if (!node.childNodes.length) node.append("\u00a0");
  return node;
}

/** A stream's text, following the newest line until the reader scrolls back. */
export class StreamView {
  constructor(stream, ctx) {
    this.stream = stream;
    this.ctx = ctx;
    this.lastSeq = 0;
    this.following = true;
    this.scrollTop = 0;
    this.missed = 0;
    this.gap = false;
    this.block = new TableBlock();
    this.lines = h("div.lines");
    this.scroller = h("div.scroller", {
      tabindex: "0", role: "log", "aria-label": ctx.streamLabel(stream), "aria-live": "off",
    }, this.lines);
    this.jump = h("button.jump", { hidden: true, onclick: () => this.follow() }, icon("chevron"), h("span"));
    this.el = h("div.stream-view", null, this.scroller, this.jump);
    this.scroller.addEventListener("scroll", () => {
      // A detached or hidden scroller reports 0; that is not the reader.
      if (!this.scroller.clientHeight) return;
      this.scrollTop = this.scroller.scrollTop;
      this.following = this.scrollTop + this.scroller.clientHeight >= this.scroller.scrollHeight - NEAR_BOTTOM;
      if (this.following) this.missed = 0;
      this.paintJump();
    }, { passive: true });
    // Resizing (keyboard, splitters) must not leave a follower stranded.
    new ResizeObserver(() => this.settle()).observe(this.scroller);
  }

  update(view) {
    const entries = view.streams?.[this.stream] || [];
    const newest = entries.at(-1)?.seq || 0;
    if (newest < this.lastSeq || !entries.length) this.reset();
    if (!entries.length) {
      if (!this.lines.childElementCount) {
        this.lines.append(h("p.empty", null, `Nothing in ${this.ctx.streamLabel(this.stream)} yet.`));
      }
      return;
    }
    let from = entries.length;
    while (from > 0 && entries[from - 1].seq > this.lastSeq) from -= 1;
    if (from === entries.length) return;
    this.lines.querySelector(":scope > .empty")?.remove();
    const fresh = document.createDocumentFragment();
    if (this.gap) {
      fresh.append(h("div.line.gap", null, "Some output was missed while disconnected"));
      this.gap = false;
    }
    const story = this.stream === "main";
    const surface = story || this.el.closest(".dock.story") ? this.ctx.prefs.storySurface : this.ctx.prefs.surface;
    let counted = 0;
    for (const entry of entries.slice(Math.max(from, entries.length - MAX_LINES))) {
      const node = lineNode(entry.line, this.ctx, { story, surface });
      for (const row of this.block.add(entry.line, node)) if (row.classList.length === 1) row.classList.add("table");
      if (!node.matches(".prompt, .blank, .echo")) counted += 1;
      fresh.append(node);
    }
    this.lines.append(fresh);
    this.lastSeq = newest;
    if (!this.following) this.missed += counted;
    const cap = this.following ? MAX_LINES : MAX_LINES_READING;
    for (let extra = this.lines.childElementCount - cap; extra > 0; extra -= 1) this.lines.firstElementChild.remove();
    this.settle();
    this.paintJump();
  }

  /** Re-render everything, after a theme change moved the readable colours. */
  repaint(view) {
    this.lines.replaceChildren();
    this.block = new TableBlock();
    this.lastSeq = 0;
    this.update(view);
  }

  reset() {
    this.lines.replaceChildren();
    this.block = new TableBlock();
    this.lastSeq = 0;
    this.missed = 0;
    this.following = true;
    this.paintJump();
  }

  /** Put the scroll position back after layout moved or resized the view. */
  settle() {
    if (!this.scroller.clientHeight) return;
    this.scroller.scrollTop = this.following ? this.scroller.scrollHeight : this.scrollTop;
  }

  follow() {
    this.following = true;
    this.missed = 0;
    this.settle();
    this.paintJump();
  }

  page(direction) {
    this.scroller.scrollBy({ top: direction * this.scroller.clientHeight * 0.85 });
  }

  paintJump() {
    this.jump.hidden = this.following;
    this.jump.lastChild.textContent = this.missed ? `${this.missed} new` : "Latest";
  }
}
