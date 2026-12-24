//! Orthogonal routing for edges a straight line would draw badly.
//!
//! Hand-drawn maps bend a wrap-around exit past the rooms in its way. This
//! pass does the same for edges whose straight line would cross a room, run
//! at an odd angle, or leave a room opposite its stated direction. Paths run
//! on a half-cell lattice, so they travel the channels between rooms; the
//! first and last step may be diagonal, which lets a "northeast" exit really
//! leave from the northeast corner. Everything else stays a straight line.
//!
//! Presentation only: rooms never move, and an edge with no reasonable route
//! keeps its straight form.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};

use super::direction::DirectionMap;
use super::overrides::RouteOverride;
use super::positioner::Cell;
use super::scene::{SceneEdge, SceneEdgeKind, SheetScene};

/// Half extent (cells) of the box a straight line must stay out of.
const ROOM_CLEARANCE: f32 = 0.3;
/// Free cells kept around the sheet for routes that go around the outside.
const MARGIN_CELLS: i32 = 4;
const STEP: u32 = 2;
const BEND: u32 = 6;
/// Meeting another line at a point (usually a clean perpendicular crossing).
const CROSS: u32 = 24;
/// Turning on another line, or passing through its corner: reads as a junction.
const TOUCH: u32 = 40;
/// Running along another line, which would make the two indistinguishable.
const OVERLAP: u32 = 80;
/// Leaving a room by a side other than the exit's stated direction.
const WRONG_EXIT: u32 = 60;
/// Routes dearer than this are worse than the line they replace.
const MAX_COST: u32 = 600;
/// Rounds of moving each route again now that the others are in place.
const REROUTE_ROUNDS: usize = 3;
/// Sheets with more routes than this skip those rounds.
const REROUTE_LIMIT: usize = 80;
/// Radius (cells) of the bump one line makes over another.
const HOP: f32 = 0.13;

/// Lattice point in half cells; rooms sit on even/even points.
type Point = (i32, i32);

const HEADINGS: [Point; 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];
const DEPARTURES: [Point; 8] = [
    (0, -1),
    (1, 0),
    (0, 1),
    (-1, 0),
    (1, -1),
    (1, 1),
    (-1, 1),
    (-1, -1),
];

fn lattice(cell: Cell) -> Point {
    (cell.x * 2, cell.y * 2)
}

fn segment_key(a: Point, b: Point) -> (Point, Point) {
    (a.min(b), a.max(b))
}

/// Lines already on the sheet, so later routes can keep clear of them.
#[derive(Default)]
struct Drawn {
    points: HashMap<Point, u32>,
    segments: HashMap<(Point, Point), u32>,
    /// Corners of routed lines.
    turns: HashMap<Point, u32>,
}

impl Drawn {
    /// Record a run that is horizontal, vertical, or exactly diagonal. Its
    /// ends are rooms, or corners recorded by the neighbouring run.
    fn add(&mut self, line: &[Point]) {
        self.each(line, |count| *count += 1);
    }

    fn remove(&mut self, line: &[Point]) {
        self.each(line, |count| *count -= 1);
    }

    fn each(&mut self, line: &[Point], change: impl Fn(&mut u32) + Copy) {
        for run in line.windows(2) {
            self.each_step(run[0], run[1], change);
        }
        for &corner in line.iter().skip(1).take(line.len().saturating_sub(2)) {
            change(self.turns.entry(corner).or_default());
        }
    }

    fn crosses(&self, p: Point) -> bool {
        self.points.get(&p).is_some_and(|&n| n > 0)
    }

    fn turns_at(&self, p: Point) -> bool {
        self.turns.get(&p).is_some_and(|&n| n > 0)
    }

    fn each_step(&mut self, a: Point, b: Point, change: impl Fn(&mut u32)) {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        if dx != 0 && dy != 0 && dx.abs() != dy.abs() {
            return;
        }
        let step = (dx.signum(), dy.signum());
        let mut at = a;
        while at != b {
            let next = (at.0 + step.0, at.1 + step.1);
            change(self.points.entry(at).or_default());
            change(self.segments.entry(segment_key(at, next)).or_default());
            at = next;
        }
        change(self.points.entry(b).or_default());
    }
}

/// Does the straight segment `a`-`b` pass through another room's box?
fn crosses_room(a: Cell, b: Cell, occupied: &HashSet<Cell>) -> bool {
    let (ax, ay) = (a.x as f32, a.y as f32);
    let (dx, dy) = ((b.x - a.x) as f32, (b.y - a.y) as f32);
    for y in a.y.min(b.y)..=a.y.max(b.y) {
        for x in a.x.min(b.x)..=a.x.max(b.x) {
            let cell = Cell { x, y };
            if cell == a || cell == b || !occupied.contains(&cell) {
                continue;
            }
            // Slab test against the room's box.
            let (mut enter, mut leave) = (0.0f32, 1.0f32);
            for (origin, delta, center) in [(ax, dx, x as f32), (ay, dy, y as f32)] {
                let (low, high) = (center - ROOM_CLEARANCE, center + ROOM_CLEARANCE);
                if delta == 0.0 {
                    if origin < low || origin > high {
                        leave = -1.0;
                    }
                    continue;
                }
                let (t1, t2) = ((low - origin) / delta, (high - origin) / delta);
                enter = enter.max(t1.min(t2));
                leave = leave.min(t1.max(t2));
            }
            if enter <= leave {
                return true;
            }
        }
    }
    false
}

fn needs_route(edge: &SceneEdge, dirs: &DirectionMap, occupied: &HashSet<Cell>) -> bool {
    if edge.kind == SceneEdgeKind::DotPair || edge.a == edge.b {
        return false;
    }
    if crosses_room(edge.a, edge.b, occupied) {
        return true;
    }
    if edge.kind != SceneEdgeKind::Directional {
        return false;
    }
    let (dx, dy) = (edge.b.x - edge.a.x, edge.b.y - edge.a.y);
    let odd_angle = dx != 0 && dy != 0 && dx.abs() != dy.abs();
    // Off at both ends, or flatly opposite at either.
    let (mut untrue, mut opposite) = (0, false);
    for (from, to, dx, dy) in [
        (edge.a_room, edge.b_room, dx, dy),
        (edge.b_room, edge.a_room, -dx, -dy),
    ]
    {
        if let Some(dir) = dirs.get(from, to) {
            let (ox, oy) = dir.offset();
            untrue += u32::from(dir.is_compass() && (ox, oy) != (dx.signum(), dy.signum()));
            opposite |= ox * dx + oy * dy <= 0;
        }
    }
    odd_angle || untrue == 2 || opposite
}

struct Search<'a> {
    occupied: &'a HashSet<Cell>,
    drawn: &'a Drawn,
    min: Point,
    max: Point,
}

impl Search<'_> {
    fn open(&self, p: Point) -> bool {
        p.0 >= self.min.0
            && p.0 <= self.max.0
            && p.1 >= self.min.1
            && p.1 <= self.max.1
            && !(p.0 % 2 == 0
                && p.1 % 2 == 0
                && self.occupied.contains(&Cell {
                    x: p.0 / 2,
                    y: p.1 / 2,
                }))
    }

    fn step_cost(&self, from: Point, to: Point) -> u32 {
        let mut cost = STEP;
        if self.drawn.segments.get(&segment_key(from, to)).is_some_and(|&n| n > 0) {
            cost += OVERLAP;
        } else if self.drawn.turns_at(to) {
            cost += TOUCH;
        } else if self.drawn.crosses(to) {
            cost += CROSS;
        }
        cost
    }

    /// Cheapest path from `start` to `goal`, or None when nothing under
    /// `MAX_COST` exists. `leave`/`arrive` are the exits' stated directions,
    /// each seen from its own room.
    fn run(
        &self,
        start: Point,
        goal: Point,
        leave: Option<Point>,
        arrive: Option<Point>,
    ) -> Option<Vec<Point>> {
        // The last step into the goal, from each side.
        let docks: HashMap<Point, Point> = DEPARTURES
            .iter()
            .map(|&d| ((goal.0 + d.0, goal.1 + d.1), d))
            .collect();
        let wrong = |stated: Option<Point>, used: Point| {
            if stated.is_some_and(|s| s != used) {
                WRONG_EXIT
            } else {
                0
            }
        };
        let turns = |at: Point, a: Point, b: Point| match a == b {
            true => 0,
            false if self.drawn.crosses(at) => BEND + TOUCH,
            false => BEND,
        };
        let estimate = |p: Point| {
            let away = (p.0 - goal.0).abs().max((p.1 - goal.1).abs());
            away as u32 * STEP
        };

        type State = (Point, Point);
        let mut best: HashMap<State, u32> = HashMap::new();
        let mut came: HashMap<State, State> = HashMap::new();
        let mut queue: BinaryHeap<Reverse<(u32, u32, State)>> = BinaryHeap::new();
        for d in DEPARTURES {
            let p = (start.0 + d.0, start.1 + d.1);
            if !self.open(p) {
                continue;
            }
            let cost = self.step_cost(start, p) + wrong(leave, d);
            best.insert((p, d), cost);
            queue.push(Reverse((cost + estimate(p), cost, (p, d))));
        }
        let goal_state = (goal, (0, 0));
        while let Some(Reverse((total, cost, state))) = queue.pop() {
            if total > MAX_COST {
                return None;
            }
            if best.get(&state).is_some_and(|&known| known < cost) {
                continue;
            }
            if state == goal_state {
                let mut path = vec![goal];
                let mut at = state;
                while let Some(&previous) = came.get(&at) {
                    path.push(previous.0);
                    at = previous;
                }
                path.push(start);
                path.reverse();
                return Some(path);
            }
            let (p, heading) = state;
            let mut visit = |next: State, cost: u32| {
                if best.get(&next).map_or(true, |&known| cost < known) {
                    best.insert(next, cost);
                    came.insert(next, state);
                    queue.push(Reverse((cost + estimate(next.0), cost, next)));
                }
            };
            if let Some(&side) = docks.get(&p) {
                let inward = (-side.0, -side.1);
                visit(
                    goal_state,
                    cost + self.step_cost(p, goal) + turns(p, heading, inward) + wrong(arrive, side),
                );
            }
            for d in HEADINGS {
                let next = (p.0 + d.0, p.1 + d.1);
                if d == (-heading.0, -heading.1) || !self.open(next) {
                    continue;
                }
                visit(
                    (next, d),
                    cost + self.step_cost(p, next) + turns(p, heading, d),
                );
            }
        }
        None
    }
}

/// Keep only the ends and the corners.
fn corners(path: &[Point]) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::new();
    for (i, &p) in path.iter().enumerate() {
        let straight = i > 0
            && i + 1 < path.len()
            && (p.0 - path[i - 1].0, p.1 - path[i - 1].1)
                == (path[i + 1].0 - p.0, path[i + 1].1 - p.1);
        if !straight {
            out.push(p);
        }
    }
    out
}

/// Draw the edges a curator routed by hand the way they said.
pub fn apply_curated(sheet: &mut SheetScene, routes: &[RouteOverride], keys: &HashMap<i64, u32>) {
    let by_pair: HashMap<(u32, u32), &RouteOverride> = routes
        .iter()
        .filter_map(|r| Some(((*keys.get(&r.a)?, *keys.get(&r.b)?), r)))
        .collect();
    for edge in &mut sheet.edges {
        let (route, from, to, reversed) =
            if let Some(route) = by_pair.get(&(edge.a_room, edge.b_room)) {
                (route, edge.a, edge.b, false)
            } else if let Some(route) = by_pair.get(&(edge.b_room, edge.a_room)) {
                (route, edge.b, edge.a, true)
            } else {
                continue;
            };
        let start = [from.x as f32, from.y as f32];
        let mut path = vec![start];
        path.extend(route.via.iter().map(|v| [start[0] + v[0], start[1] + v[1]]));
        path.push([to.x as f32, to.y as f32]);
        if reversed {
            path.reverse();
        }
        edge.path = path;
        if edge.kind == SceneEdgeKind::Stub {
            edge.kind = SceneEdgeKind::Directional;
        }
    }
}

/// Give every badly drawn edge of a sheet a routed `path`.
pub fn route_edges(sheet: &mut SheetScene, dirs: &DirectionMap) {
    let occupied: HashSet<Cell> = sheet.rooms.iter().map(|r| r.cell).collect();
    let mut pending: Vec<usize> = Vec::new();
    let mut drawn = Drawn::default();
    for (i, edge) in sheet.edges.iter().enumerate() {
        if !edge.path.is_empty() {
            // Curated: drawn as given, and others keep clear of it.
            let line: Vec<Point> = edge
                .path
                .iter()
                .map(|&[x, y]| ((x * 2.0).round() as i32, (y * 2.0).round() as i32))
                .collect();
            drawn.add(&line);
        } else if needs_route(edge, dirs, &occupied) {
            pending.push(i);
        } else if !matches!(edge.kind, SceneEdgeKind::Stub | SceneEdgeKind::DotPair) {
            drawn.add(&[lattice(edge.a), lattice(edge.b)]);
        }
    }
    if pending.is_empty() {
        return;
    }
    // Short links claim the near channels; long wraps go around them. Room
    // ids break ties, so the result never depends on map iteration order.
    pending.sort_by_key(|&i| {
        let e = &sheet.edges[i];
        (
            (e.a.x - e.b.x).abs() + (e.a.y - e.b.y).abs(),
            e.a_room.min(e.b_room),
            e.a_room.max(e.b_room),
        )
    });
    let bound = |pick: fn(i32, i32) -> i32, pad: i32| {
        occupied
            .iter()
            .map(|c| (c.x, c.y))
            .reduce(|a, b| (pick(a.0, b.0), pick(a.1, b.1)))
            .map(|(x, y)| ((x + pad) * 2, (y + pad) * 2))
            .unwrap_or_default()
    };
    let (min, max) = (bound(i32::min, -MARGIN_CELLS), bound(i32::max, MARGIN_CELLS));
    let mut routes: HashMap<usize, Vec<Point>> = HashMap::new();
    let rounds = if pending.len() > REROUTE_LIMIT { 0 } else { REROUTE_ROUNDS };
    for _ in 0..=rounds {
        let mut changed = false;
        for &i in &pending {
            let before = routes.remove(&i);
            if let Some(path) = &before {
                drawn.remove(path);
            }
            let search = Search {
                occupied: &occupied,
                drawn: &drawn,
                min,
                max,
            };
            let after = route(&sheet.edges[i], dirs, &search);
            if let Some(path) = &after {
                drawn.add(path);
            }
            changed |= before != after;
            if let Some(path) = after {
                routes.insert(i, path);
            }
        }
        if !changed {
            break;
        }
    }
    for (i, path) in routes {
        let edge = &mut sheet.edges[i];
        edge.path = path
            .iter()
            .map(|&(x, y)| [x as f32 / 2.0, y as f32 / 2.0])
            .collect();
        if edge.kind == SceneEdgeKind::Stub {
            edge.kind = SceneEdgeKind::Directional;
        }
    }
}

/// The corners of the best route for `edge`, from its `a` end to its `b` end.
fn route(edge: &SceneEdge, dirs: &DirectionMap, search: &Search) -> Option<Vec<Point>> {
    // Always search from the lower room id, again for a stable result.
    let forward = edge.a_room <= edge.b_room;
    let ((from, from_cell), (to, to_cell)) = if forward {
        ((edge.a_room, edge.a), (edge.b_room, edge.b))
    } else {
        ((edge.b_room, edge.b), (edge.a_room, edge.a))
    };
    let stated = |a: u32, b: u32| {
        dirs.get(a, b)
            .filter(|d| d.is_compass())
            .map(|d| d.offset())
    };
    let path = search.run(
        lattice(from_cell),
        lattice(to_cell),
        stated(from, to),
        stated(to, from),
    )?;
    let mut points = corners(&path);
    if !forward {
        points.reverse();
    }
    Some(points)
}

/// Where two runs cross, as a distance along the first; None when they only
/// touch at an end or run in parallel.
fn crossing(p: [[f32; 2]; 2], q: [[f32; 2]; 2]) -> Option<f32> {
    let (rx, ry) = (p[1][0] - p[0][0], p[1][1] - p[0][1]);
    let (sx, sy) = (q[1][0] - q[0][0], q[1][1] - q[0][1]);
    let denominator = rx * sy - ry * sx;
    if denominator.abs() < 1e-6 {
        return None;
    }
    let (ox, oy) = (q[0][0] - p[0][0], q[0][1] - p[0][1]);
    let t = (ox * sy - oy * sx) / denominator;
    let u = (ox * ry - oy * rx) / denominator;
    let inside = |v: f32| v > 1e-3 && v < 1.0 - 1e-3;
    (inside(t) && inside(u)).then(|| t * rx.hypot(ry))
}

/// Give lines that cross another a small bump there, so a crossing cannot be
/// read as a junction. The flatter line of the two gets it.
pub fn hop_crossings(sheet: &mut SheetScene) {
    struct Run {
        edge: usize,
        ends: [[f32; 2]; 2],
    }
    let mut runs: Vec<Run> = Vec::new();
    for (edge, e) in sheet.edges.iter().enumerate() {
        if matches!(e.kind, SceneEdgeKind::Stub | SceneEdgeKind::DotPair) {
            continue;
        }
        runs.extend(e.line().windows(2).map(|w| Run {
            edge,
            ends: [w[0], w[1]],
        }));
    }
    let slope = |r: &Run| {
        let [a, b] = r.ends;
        (b[1] - a[1]).abs() / (b[0] - a[0]).abs().max(1e-6)
    };
    let apart = |a: &Run, b: &Run, axis: usize| {
        let ([a0, a1], [b0, b1]) = (a.ends, b.ends);
        a0[axis].max(a1[axis]) < b0[axis].min(b1[axis])
            || b0[axis].max(b1[axis]) < a0[axis].min(a1[axis])
    };
    let mut hops: Vec<Vec<f32>> = vec![Vec::new(); runs.len()];
    for i in 0..runs.len() {
        for j in i + 1..runs.len() {
            let (a, b) = (&runs[i], &runs[j]);
            if a.edge == b.edge || apart(a, b, 0) || apart(a, b, 1) {
                continue;
            }
            let (over, under) = if slope(a) < slope(b) { (i, j) } else { (j, i) };
            if let Some(at) = crossing(runs[over].ends, runs[under].ends) {
                hops[over].push(at);
            }
        }
    }
    let mut lines: HashMap<usize, Vec<[f32; 2]>> = HashMap::new();
    let hopping: HashSet<usize> = (0..runs.len())
        .filter(|&i| !hops[i].is_empty())
        .map(|i| runs[i].edge)
        .collect();
    for (run, mut at) in runs.into_iter().zip(hops) {
        if !hopping.contains(&run.edge) {
            continue;
        }
        let [a, b] = run.ends;
        let length = (b[0] - a[0]).hypot(b[1] - a[1]);
        let along = [(b[0] - a[0]) / length, (b[1] - a[1]) / length];
        // Bumps rise toward the top of the map, or rightward off a vertical.
        let mut up = [along[1], -along[0]];
        if up[1] > 0.0 || (up[1] == 0.0 && up[0] < 0.0) {
            up = [-up[0], -up[1]];
        }
        let line = lines.entry(run.edge).or_insert_with(|| vec![a]);
        at.sort_by(f32::total_cmp);
        let mut clear_from = HOP;
        for center in at {
            if center < clear_from || center > length - HOP {
                continue;
            }
            clear_from = center + 2.0 * HOP;
            for (step, rise) in [(-1.0, 0.0), (-0.7, 0.7), (0.0, 1.0), (0.7, 0.7), (1.0, 0.0)] {
                let (d, h) = (center + step * HOP, rise * HOP);
                line.push([
                    a[0] + along[0] * d + up[0] * h,
                    a[1] + along[1] * d + up[1] * h,
                ]);
            }
        }
        line.push(b);
    }
    for (edge, line) in lines {
        sheet.edges[edge].hopped = line;
    }
}

#[cfg(test)]
mod tests {
    use super::super::{build_scene, generate_layout, overrides, LocationOverrides};
    use super::*;
    use crate::core::mapdb::{rooms_from_array, RoomTable};

    /// A row of four rooms whose ends also connect: 1's west exit wraps to 4.
    const WRAP: &str = r#"[
        {"id": 1, "uid": [101], "title": ["[A]"], "location": "T", "wayto": {"2": "east", "4": "west"}},
        {"id": 2, "uid": [102], "title": ["[B]"], "location": "T", "wayto": {"1": "west", "3": "east"}},
        {"id": 3, "uid": [103], "title": ["[C]"], "location": "T", "wayto": {"2": "west", "4": "east"}},
        {"id": 4, "uid": [104], "title": ["[D]"], "location": "T", "wayto": {"3": "west", "1": "east"}}
    ]"#;

    fn wrapped_scene() -> super::super::MapScene {
        let mut rooms = rooms_from_array(WRAP).unwrap();
        let mut layout = generate_layout(&mut rooms);
        let lookup = RoomTable::new(&rooms);
        // Pin them in reading order, the way a curated map would.
        let mut curated = LocationOverrides::default();
        for x in 0..4 {
            curated.room_pins.insert(101 + x as i64, Cell { x, y: 0 });
        }
        overrides::apply(&mut layout, &lookup, &curated);
        build_scene("T", &layout, &lookup, &[])
    }

    #[test]
    fn wrap_around_exit_goes_around_the_rooms() {
        let scene = wrapped_scene();
        let wrap = scene
            .outdoor
            .edges
            .iter()
            .find(|e| e.a_room.min(e.b_room) == 1 && e.a_room.max(e.b_room) == 4)
            .expect("wrap edge");
        assert!(wrap.path.len() > 2, "{:?}", wrap.path);
        assert_eq!(wrap.path[0], [wrap.a.x as f32, wrap.a.y as f32]);
        assert_eq!(
            wrap.path[wrap.path.len() - 1],
            [wrap.b.x as f32, wrap.b.y as f32]
        );
        // No run of the path passes through a room.
        let rooms: HashSet<Cell> = scene.outdoor.rooms.iter().map(|r| r.cell).collect();
        for pair in wrap.path.windows(2) {
            let (dx, dy) = (pair[1][0] - pair[0][0], pair[1][1] - pair[0][1]);
            let steps = (dx.abs().max(dy.abs()) * 2.0) as i32;
            for t in 0..=steps {
                let x = pair[0][0] + dx * t as f32 / steps as f32;
                let y = pair[0][1] + dy * t as f32 / steps as f32;
                let ends = [x, y] == wrap.path[0] || [x, y] == wrap.path[wrap.path.len() - 1];
                let on_cell = x.fract() == 0.0 && y.fract() == 0.0;
                let cell = Cell {
                    x: x as i32,
                    y: y as i32,
                };
                assert!(ends || !on_cell || !rooms.contains(&cell), "hits {cell:?}");
            }
        }
        // It leaves room 1 westward, as the exit says.
        let first = if wrap.a_room == 1 {
            wrap.path[1]
        } else {
            wrap.path[wrap.path.len() - 2]
        };
        assert!(first[0] < 0.0 && first[1] == 0.0, "{:?}", wrap.path);
    }

    #[test]
    fn clean_edges_stay_straight() {
        let scene = wrapped_scene();
        let routed = scene.outdoor.edges.iter().filter(|e| !e.path.is_empty());
        assert_eq!(routed.count(), 1);
    }

    #[test]
    fn curated_route_wins_from_either_end() {
        let mut scene = wrapped_scene();
        let keys = HashMap::from([(104, 4), (101, 1)]);
        let route = RouteOverride {
            a: 104,
            b: 101,
            via: vec![[0.0, 2.0], [-3.0, 2.0]],
        };
        apply_curated(&mut scene.outdoor, &[route], &keys);
        let is_wrap = |e: &&SceneEdge| e.a_room.min(e.b_room) == 1 && e.a_room.max(e.b_room) == 4;
        let edge = scene.outdoor.edges.iter().find(is_wrap).unwrap();
        let mut path = edge.path.clone();
        if edge.a_room == 4 {
            path.reverse();
        }
        assert_eq!(path, vec![[0.0, 0.0], [0.0, 2.0], [3.0, 2.0], [3.0, 0.0]]);
    }

    #[test]
    fn crossing_lines_hop_once() {
        let cell = |x, y| Cell { x, y };
        let edge = |a, b, a_room, b_room| SceneEdge {
            a,
            b,
            a_room,
            b_room,
            group: 0,
            kind: SceneEdgeKind::Directional,
            label: None,
            path: Vec::new(),
            hopped: Vec::new(),
        };
        let mut sheet = SheetScene {
            edges: vec![
                edge(cell(1, 0), cell(1, 2), 1, 2),
                edge(cell(0, 1), cell(2, 1), 3, 4),
                // Meets the first line only at its end: a junction, no hop.
                edge(cell(1, 2), cell(3, 2), 2, 5),
            ],
            ..Default::default()
        };
        hop_crossings(&mut sheet);
        assert!(sheet.edges[0].hopped.is_empty());
        assert!(sheet.edges[2].hopped.is_empty());
        let hopped = &sheet.edges[1].hopped;
        assert_eq!((hopped[0], hopped[hopped.len() - 1]), ([0.0, 1.0], [2.0, 1.0]));
        assert_eq!(hopped[3], [1.0, 1.0 - HOP]);
    }
}
