import assert from "node:assert/strict";
import test, { mock } from "node:test";
import { paintFigure, SETTLE_MS } from "./figure.js";

/** Just enough of a page for the doll: elements, their children, and data attributes. */
class Element {
  constructor() { this.children = []; this.className = ""; this.style = { setProperty: (name, value) => { this.style[name] = value; } }; }
  dataset = new Proxy({}, { set: (data, key, value) => { data[key] = String(value); return true; } });
  title = "";
  get firstElementChild() { return this.children[0]; }
  append(...nodes) { for (const node of nodes) { node.parent = this; this.children.push(node); } }
  replaceChildren(...nodes) { this.children = []; this.append(...nodes); }
  remove() { this.parent.children = this.parent.children.filter((node) => node !== this); }
  addEventListener() {}
  setAttribute() {}
  querySelectorAll() { return this.children.filter((node) => node.className === "dot"); }
}
globalThis.document = { createElement: () => new Element() };

const doll = { file: "a.png", src: "a.png", anchors: { head: [0.5, 0.1], chest: [0.5, 0.4] }, dots: { diameter: 0.05 } };
const dotsOf = (figure) => figure.firstElementChild.querySelectorAll();
const levels = (figure) => Object.fromEntries(dotsOf(figure).map((dot) => [dot.dataset.part, dot.dataset.level]));

test("a repaint keeps the markers it already has", () => {
  const figure = new Element();
  paintFigure(figure, { head: 1, chest: 2 }, doll);
  const [head, chest] = dotsOf(figure);
  paintFigure(figure, { head: 1, chest: 2 }, doll);
  assert.deepEqual(dotsOf(figure), [head, chest]);
  paintFigure(figure, { head: 5 }, doll);
  assert.deepEqual(dotsOf(figure), [head]);
  assert.equal(head.title, "head: scar 2");
});

test("a clear that is filled again at once never shows", () => {
  mock.timers.enable({ apis: ["setTimeout"] });
  try {
    const figure = new Element();
    paintFigure(figure, { head: 1 }, doll);
    paintFigure(figure, {}, doll);
    assert.deepEqual(levels(figure), { head: "1" });
    paintFigure(figure, { head: 2 }, doll);
    mock.timers.tick(SETTLE_MS * 2);
    assert.deepEqual(levels(figure), { head: "2" });
    // Healed for good: later paints do not put it off.
    paintFigure(figure, {}, doll);
    mock.timers.tick(SETTLE_MS - 1);
    paintFigure(figure, {}, doll);
    mock.timers.tick(1);
    assert.deepEqual(levels(figure), {});
  } finally {
    mock.timers.reset();
  }
});
