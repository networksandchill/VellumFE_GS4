/**
 * The map: one canvas for both the generated map and Lich's painted ones.
 * Camera math and hit testing come from Despana's tested viewport model.
 */
import { ClassicRoomStore, DesktopMapViewport, classicRoomAtViewportPoint, edgeLine } from "../despana/map.js";
import { h, iconButton } from "./dom.js";
import { openMenu } from "./menus.js";

export class MapView {
  constructor(ctx) {
    this.ctx = ctx;
    this.viewport = this.newViewport(30);
    this.live = { scene: null, state: null };
    /** The small map only follows; panning and other maps need the full size. */
    this.expanded = false;
    this.browse = null;
    this.image = null;
    this.imageName = null;
    this.imageCamera = { x: 0, y: 0, scale: 0.8 };
    this.rooms = new ClassicRoomStore(async (name) => {
      const response = await fetch(ctx.assetUrl(`api/v1/maps/classic/${encodeURIComponent(name)}/rooms`));
      if (!response.ok) throw new Error(`rooms: ${response.status}`);
      return response.json();
    });
    this.requestId = 0;
    this.pending = new Map();
    this.pointers = new Map();

    this.canvas = h("canvas", { tabindex: "0", role: "img", "aria-label": "Map. Click a room to travel there." });
    this.note = h("p.map-note", { hidden: true });
    this.place = h("button.map-place", { hidden: true, title: "Find a map", onclick: () => this.pickLocation() });
    this.modeButton = iconButton("palette", "Drawn or painted map", () => {
      ctx.prefs.set({ mapMode: this.painted ? "drawn" : "painted" });
      this.browse = null;
      this.update(ctx.view());
      this.center();
    });
    this.stop = h("button.map-stop", { hidden: true, onclick: () => ctx.send(".go2 stop") }, "Stop");
    this.el = h("div.map", null, this.canvas, this.note,
      h("div.map-top", null, this.place, this.stop),
      h("div.map-tools", null,
        iconButton("plus", "Zoom in", () => this.zoom(-1)),
        iconButton("minus", "Zoom out", () => this.zoom(1)),
        this.centerButton = iconButton("target", "Center on me", () => this.center(), { hidden: true }),
        this.modeButton,
        iconButton("expand", "Full-size map", () => ctx.expandPanel("map"))));
    this.bind();
    new ResizeObserver(() => this.schedule()).observe(this.canvas);
  }

  newViewport(pixelsPerCell) {
    return new DesktopMapViewport({ pixelsPerCell, minPixelsPerCell: 5, maxPixelsPerCell: 72 });
  }

  /** Called when the map moves into, or back out of, the full-size view. */
  resized(expanded) {
    this.expanded = expanded;
    this.place.hidden = !expanded;
    this.centerButton.hidden = !expanded;
    if (!expanded) {
      this.browse = null;
      this.imageKey = null;
    }
    const scene = this.browse?.scene || this.live.scene;
    let scale = 30;
    if (expanded && scene?.rooms.length) {
      const span = (values) => values.reduce((a, b) => Math.max(a, b)) - values.reduce((a, b) => Math.min(a, b)) + 3;
      const { clientWidth, clientHeight } = this.canvas;
      const fit = Math.min(clientWidth / span(scene.rooms.map(({ x }) => x)), clientHeight / span(scene.rooms.map(({ y }) => y)));
      scale = Math.max(30, Math.min(64, fit));
    }
    const { browse } = this;
    this.viewport = this.newViewport(scale);
    if (browse) this.showBrowsed(browse);
    else this.update(this.ctx.view());
  }

  get painted() {
    return this.ctx.prefs.get("mapMode") === "painted" && !this.browse;
  }

  update(view) {
    this.live = { scene: view.mapScene, state: view.mapState };
    if (!this.browse) this.viewport.setFrame(this.live);
    // On its own the viewport recentres only on entering a new area.
    if (!this.expanded) this.viewport.center();
    const travel = view.mapState?.travel;
    this.stop.hidden = !travel;
    if (travel) this.stop.textContent = `Stop · ${travel.done}/${travel.total}${travel.eta ? ` · ${travel.eta}` : ""}`;
    this.place.textContent = this.browse?.location || view.mapState?.location || "Unmapped";
    const classic = view.mapState?.classic;
    if (this.painted && classic) this.loadImage(classic);
    this.schedule();
  }

  shown() {
    this.schedule();
  }

  loadImage(classic) {
    const rect = classic.roomRect;
    const key = `${classic.image}|${rect.join()}`;
    if (this.imageKey !== key) {
      this.imageKey = key;
      this.imageCamera.x = (rect[0] + rect[2]) / 2;
      this.imageCamera.y = (rect[1] + rect[3]) / 2;
    }
    if (this.imageName === classic.image) return;
    this.imageName = classic.image;
    this.image = null;
    const image = new Image();
    image.onload = () => {
      if (this.imageName !== classic.image) return;
      this.image = image;
      this.schedule();
    };
    image.onerror = () => {
      if (this.imageName === classic.image) this.imageName = null;
    };
    image.src = this.ctx.assetUrl(`api/v1/maps/classic/${encodeURIComponent(classic.image)}`);
    this.rooms.load(classic.image);
  }

  // ---- Browsing other locations ------------------------------------------

  request(kind, extra = {}) {
    const requestId = ++this.requestId;
    return new Promise((resolve) => {
      try {
        this.ctx.session.dispatch({ kind, requestId, ...extra });
        this.pending.set(requestId, resolve);
      } catch (error) {
        this.ctx.toast(error.message, "error");
      }
    });
  }

  receive(event) {
    this.pending.get(event.requestId)?.(event);
    this.pending.delete(event.requestId);
  }

  async pickLocation() {
    const { locations } = await this.request("map-locations");
    openMenu(this.place, [
      { label: "Follow me", icon: "target", checked: !this.browse, run: () => this.center() },
      { heading: "Locations" },
      ...locations.map((location) => ({
        label: location,
        checked: this.browse?.location === location,
        run: () => this.browseTo(location),
      })),
    ], { filter: "Find a location", title: "Maps" });
  }

  async browseTo(location) {
    const { scene, error } = await this.request("map-view", { location });
    if (!scene?.rooms.length) {
      this.ctx.toast(error || "No map for that location", "error");
      return;
    }
    this.browse = { location, scene };
    this.place.textContent = location;
    this.showBrowsed(this.browse);
  }

  showBrowsed({ location, scene }) {
    const xs = scene.rooms.map((room) => room.x);
    const ys = scene.rooms.map((room) => room.y);
    const middle = (values) => (values.reduce((a, b) => Math.min(a, b)) + values.reduce((a, b) => Math.max(a, b))) / 2;
    this.viewport.setFrame({ scene, state: { available: true, location, room: null, cell: [middle(xs), middle(ys)] } });
    this.viewport.center();
    this.schedule();
  }

  center() {
    this.browse = null;
    this.imageKey = null;
    this.update(this.ctx.view());
    this.viewport.center();
    this.schedule();
  }

  // ---- Input ---------------------------------------------------------------

  position(event) {
    const rect = this.canvas.getBoundingClientRect();
    return { x: event.clientX - rect.left, y: event.clientY - rect.top, width: rect.width, height: rect.height };
  }

  zoom(deltaY, at = {}) {
    if (this.painted) {
      const { x = 0, y = 0, width = 0, height = 0 } = at;
      const camera = this.imageCamera;
      const scale = Math.min(4, Math.max(0.08, camera.scale * (deltaY < 0 ? 1.15 : 1 / 1.15)));
      const [dx, dy] = [x - width / 2, y - height / 2];
      camera.x += dx / camera.scale - dx / scale;
      camera.y += dy / camera.scale - dy / scale;
      camera.scale = scale;
    } else {
      this.viewport.zoomWheel({ deltaY, ...at });
    }
    this.schedule();
  }

  bind() {
    const canvas = this.canvas;
    canvas.addEventListener("wheel", (event) => {
      event.preventDefault();
      this.zoom(event.deltaY, this.expanded ? this.position(event) : {});
    }, { passive: false });
    canvas.addEventListener("pointerdown", (event) => {
      if (event.button !== 0) return;
      canvas.setPointerCapture(event.pointerId);
      this.pointers.set(event.pointerId, { x: event.clientX, y: event.clientY });
      if (this.pointers.size === 1) {
        this.travelled = 0;
        this.viewport.beginDrag({ pointerId: event.pointerId, x: event.clientX, y: event.clientY });
      } else {
        // A second finger turns the drag into a pinch, never a tap.
        this.travelled = Infinity;
        for (const id of this.pointers.keys()) this.viewport.endDrag(id);
        this.pinch = this.spread();
      }
    });
    canvas.addEventListener("pointermove", (event) => {
      const last = this.pointers.get(event.pointerId);
      if (!last) {
        this.hover(event);
        return;
      }
      const [dx, dy] = [event.clientX - last.x, event.clientY - last.y];
      this.pointers.set(event.pointerId, { x: event.clientX, y: event.clientY });
      if (this.pointers.size > 1) {
        const spread = this.spread();
        if (Math.abs(spread / this.pinch - 1) > 0.12) {
          this.zoom(this.pinch - spread);
          this.pinch = spread;
        }
        return;
      }
      this.travelled += Math.hypot(dx, dy);
      if (!this.expanded) return;
      if (this.painted) {
        this.imageCamera.x -= dx / this.imageCamera.scale;
        this.imageCamera.y -= dy / this.imageCamera.scale;
      } else {
        this.viewport.dragTo({ pointerId: event.pointerId, x: event.clientX, y: event.clientY });
      }
      this.schedule();
    });
    const release = (event) => {
      if (!this.pointers.delete(event.pointerId)) return;
      this.viewport.endDrag(event.pointerId);
      if (event.type !== "pointerup" || this.travelled > 6 || this.pointers.size) return;
      const room = this.roomAt(event);
      if (room === null) return;
      if (event.metaKey || event.ctrlKey) {
        navigator.clipboard?.writeText(String(room));
        this.ctx.toast(`Copied room ${room}`);
      } else {
        this.ctx.send(`.go2 ${room}`);
      }
    };
    canvas.addEventListener("pointerup", release);
    canvas.addEventListener("pointercancel", release);
    canvas.addEventListener("keydown", (event) => {
      if (event.key === "+" || event.key === "=") this.zoom(-1);
      else if (event.key === "-") this.zoom(1);
      else if (event.key === "Home") this.center();
      else return;
      event.preventDefault();
    });
  }

  spread() {
    const [a, b] = [...this.pointers.values()];
    return Math.max(1, Math.hypot(a.x - b.x, a.y - b.y));
  }

  roomAt(event) {
    const at = this.position(event);
    return this.painted
      ? classicRoomAtViewportPoint({ ...at, camera: this.imageCamera, rooms: this.rooms.get(this.imageName) || [] })
      : this.viewport.roomAtViewportPoint(at);
  }

  hover(event) {
    const room = this.roomAt(event);
    this.canvas.style.cursor = room !== null ? "pointer" : this.expanded ? "grab" : "default";
    this.canvas.title = room === null ? "" : `Room ${room} — click to travel`;
  }

  // ---- Drawing -------------------------------------------------------------

  schedule() {
    if (this.frame) return;
    this.frame = requestAnimationFrame(() => {
      this.frame = null;
      this.draw();
    });
  }

  draw() {
    const { clientWidth: width, clientHeight: height } = this.canvas;
    if (!width || !height) return;
    const ratio = window.devicePixelRatio || 1;
    if (this.canvas.width !== Math.round(width * ratio) || this.canvas.height !== Math.round(height * ratio)) {
      this.canvas.width = Math.round(width * ratio);
      this.canvas.height = Math.round(height * ratio);
    }
    const g = this.canvas.getContext("2d");
    g.setTransform(ratio, 0, 0, ratio, 0, 0);
    g.clearRect(0, 0, width, height);
    const css = getComputedStyle(this.el);
    const color = (name) => css.getPropertyValue(name).trim();
    if (this.painted) this.drawPainted(g, width, height, color);
    else this.drawScene(g, width, height, color);
  }

  showNote(text) {
    this.note.hidden = !text;
    this.note.textContent = text || "";
  }

  drawPainted(g, width, height, color) {
    const classic = this.live.state?.classic;
    if (!classic || !this.image) {
      this.showNote(classic ? "Loading map…" : "No painted map for this room");
      return;
    }
    this.showNote("");
    const { x, y, scale } = this.imageCamera;
    const left = width / 2 - x * scale;
    const top = height / 2 - y * scale;
    g.imageSmoothingQuality = "high";
    g.drawImage(this.image, left, top, this.image.naturalWidth * scale, this.image.naturalHeight * scale);
    const [x1, y1, x2, y2] = classic.roomRect;
    this.beacon(g, left + ((x1 + x2) / 2) * scale, top + ((y1 + y2) / 2) * scale,
      Math.max(8, ((x2 - x1) * scale) / 2), color);
  }

  beacon(g, x, y, radius, color) {
    g.save();
    g.strokeStyle = color("--gold-bright");
    g.shadowColor = color("--gold-bright");
    g.shadowBlur = 14;
    g.lineWidth = 2;
    g.beginPath();
    g.arc(x, y, radius, 0, Math.PI * 2);
    g.stroke();
    g.restore();
  }

  drawScene(g, width, height, color) {
    const { scene, state, camera } = this.viewport.snapshot();
    if (!scene || !state.cell || !state.available) {
      this.showNote("This room is not on the map");
      return;
    }
    this.showNote("");
    const unit = camera.pixelsPerCell;
    const px = (x) => (x - camera.x) * unit + width / 2;
    const py = (y) => (y - camera.y) * unit + height / 2;
    const visible = (x, y) => x > -unit * 2 && y > -unit * 2 && x < width + unit * 2 && y < height + unit * 2;
    const line = color("--map-line");
    const label = color("--ink-dim");
    const size = Math.max(4, Math.min(20, unit * 0.5));
    const family = color("--ui");
    const font = (px_) => `500 ${px_}px ${family}`;
    g.lineCap = "round";
    g.textAlign = "center";

    for (const edge of scene.edges) {
      const [ax, ay, bx, by] = [px(edge.x1), py(edge.y1), px(edge.x2), py(edge.y2)];
      const route = edgeLine(edge);
      if (!route.routed && !visible(ax, ay) && !visible(bx, by)) continue;
      g.strokeStyle = line;
      g.lineWidth = Math.max(1, unit * 0.07);
      if (edge.kind === 0 || edge.kind === 1) {
        g.setLineDash(edge.kind === 1 ? [3, 5] : []);
        g.beginPath();
        route.points.forEach(([x, y], i) => (i ? g.lineTo(px(x), py(y)) : g.moveTo(px(x), py(y))));
        g.stroke();
        if (edge.kind === 1 && edge.label && unit >= 24) {
          g.fillStyle = label;
          g.font = font(11);
          g.fillText(edge.label, px(route.label[0]), py(route.label[1]) - 4);
        }
      } else if (edge.kind === 2) {
        // Too long to draw whole: a stub at each end.
        const length = Math.hypot(bx - ax, by - ay) || 1;
        const [ux, uy] = [((bx - ax) / length) * unit * 0.8, ((by - ay) / length) * unit * 0.8];
        g.setLineDash([3, 4]);
        g.beginPath();
        g.moveTo(ax, ay);
        g.lineTo(ax + ux, ay + uy);
        g.moveTo(bx, by);
        g.lineTo(bx - ux, by - uy);
        g.stroke();
      }
    }
    g.setLineDash([2, 5]);
    g.strokeStyle = color("--gold");
    for (const edge of state.ghostEdges) {
      g.beginPath();
      g.moveTo(px(edge.x1), py(edge.y1));
      g.lineTo(px(edge.x2), py(edge.y2));
      g.stroke();
    }
    g.setLineDash([]);

    const box = (x, y, half) => {
      g.beginPath();
      g.roundRect(x - half, y - half, half * 2, half * 2, Math.max(1.5, half * 0.35));
    };
    g.lineWidth = 1.25;
    for (const room of scene.rooms) {
      const [x, y] = [px(room.x), py(room.y)];
      if (!visible(x, y)) continue;
      box(x, y, size / 2);
      g.fillStyle = color(room.entrance ? "--map-door" : "--map-room");
      g.strokeStyle = color(room.entrance ? "--gold" : "--map-edge");
      g.fill();
      g.stroke();
    }
    const here = state.inGhost ? null : scene.rooms.find((room) => room.i === state.room);
    for (const ghost of state.ghosts) {
      box(px(ghost.x), py(ghost.y), size / 2);
      g.strokeStyle = color("--gold");
      g.stroke();
      if (ghost.current) this.beacon(g, px(ghost.x), py(ghost.y), size, color);
    }
    if (here) {
      box(px(here.x), py(here.y), size / 2);
      g.fillStyle = color("--gold-bright");
      g.fill();
      this.beacon(g, px(here.x), py(here.y), size * 0.95, color);
    }
    if (unit >= 16) {
      g.fillStyle = label;
      g.font = font(12);
      for (const entry of scene.labels) {
        const [x, y] = [px(entry.x), py(entry.y)];
        if (visible(x, y)) g.fillText(entry.text, x, y - size / 2 - 4);
      }
    }
  }
}
