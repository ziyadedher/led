//! Maze runner — a 31×31 maze (2 px pitch) is carved live, then
//! solved live, then its shortest path lights up in gold; a short
//! hold, a pixel dissolve, and a fresh maze begins. A story with a
//! beginning, middle and end, every ~30 s.
//!
//! Carvers: recursive backtracker (long winding corridors, watch it
//! retreat out of dead ends), randomized Prim (a crystal growing from
//! a seed), Kruskal (scattered fragments, each its own color, merging
//! until one remains), or `Cycle` through all three. Solvers: a BFS
//! flood that paints distance as a color wave, or a wall-following
//! mouse.
//!
//! State lives in the `SimHost` (≈10 KB of byte/u16 grids). All
//! randomness is integer hashing of (seed, cycle, counter), so the
//! driver and the WASM preview agree. Work per step is a handful of
//! cell operations; the render is one pass over a 63×63 byte grid.

use embedded_graphics::{pixelcolor::Rgb888, prelude::*};
use serde::{Deserialize, Serialize};

use crate::frames::kit::{finite_clamp, hash2, hash3, hue, lerp, mix, scale, Frame, C3};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Deserialize, Serialize)]
pub enum MazeAlgorithm {
    /// Rotate backtracker → Prim → Kruskal, one per maze.
    #[default]
    Cycle,
    Backtracker,
    Prim,
    Kruskal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Deserialize, Serialize)]
pub enum MazeSolver {
    /// Breadth-first flood, colored by distance from the entrance.
    #[default]
    Flood,
    /// A right-hand wall follower leaving a trail.
    Mouse,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Deserialize, Serialize)]
pub enum MazePalette {
    #[default]
    Rainbow,
    Ice,
    Ember,
}

fn d_speed() -> f32 { 1.0 }

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct MazeConfig {
    #[serde(default)]
    pub algorithm: MazeAlgorithm,
    #[serde(default)]
    pub solver: MazeSolver,
    #[serde(default)]
    pub palette: MazePalette,
    /// Carve/solve tempo. Clamped [0.25, 4].
    #[serde(default = "d_speed")]
    pub speed: f32,
}

impl Default for MazeConfig {
    fn default() -> Self {
        Self {
            algorithm: MazeAlgorithm::Cycle,
            solver: MazeSolver::Flood,
            palette: MazePalette::Rainbow,
            speed: d_speed(),
        }
    }
}

const N: usize = 31;
const CELLS: usize = N * N;
const START: usize = 0;
const EXIT: usize = CELLS - 1;

const EAST: u8 = 1;
const SOUTH: u8 = 2;
const IN: u8 = 4;
const STACKED: u8 = 8;
const FRONTIER: u8 = 16;

/// Ops per step at speed 1, Q8.
const RATE_CARVE: u32 = 640; // 2.5 cells/step
const RATE_SOLVE: u32 = 480;
const RATE_MOUSE: u32 = 640;
const RATE_PATH: u32 = 768;
const HOLD_STEPS: u32 = 240;
const DISSOLVE_STEPS: u32 = 90;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Carve,
    Solve,
    Path,
    Hold,
    Dissolve,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Carver {
    Backtracker,
    Prim,
    Kruskal,
}

pub struct State {
    algorithm: MazeAlgorithm,
    solver: MazeSolver,
    seed: u32,
    cycle: u32,
    carver: Carver,
    phase: Phase,
    phase_steps: u32,
    /// Q8 op accumulator.
    acc: u32,
    /// Per-cell flags (EAST/SOUTH open, IN maze, STACKED, FRONTIER).
    cell: Vec<u8>,
    /// Carve order + 1 (0 = not carved) — drives the carve colors.
    order: Vec<u16>,
    carved: u16,
    /// Backtracker stack / Prim frontier.
    work: Vec<u16>,
    /// Kruskal: shuffled edge ids, cursor, union-find parents + sizes.
    edges: Vec<u16>,
    edge_pos: usize,
    parent: Vec<u16>,
    size: Vec<u16>,
    /// BFS distance + 1 (0 = unreached) / mouse visit counts.
    dist: Vec<u16>,
    queue: Vec<u16>,
    qhead: usize,
    mouse: (u16, u8),
    /// Shortest path, entrance → exit, and how much is revealed.
    path: Vec<u16>,
    path_shown: usize,
    counter: u32,
}

impl State {
    #[must_use]
    pub fn new(cfg: &MazeConfig, seed: u32) -> Self {
        let mut s = Self {
            algorithm: cfg.algorithm,
            solver: cfg.solver,
            seed: mix(seed),
            cycle: 0,
            carver: Carver::Backtracker,
            phase: Phase::Carve,
            phase_steps: 0,
            acc: 0,
            cell: vec![0; CELLS],
            order: vec![0; CELLS],
            carved: 0,
            work: Vec::with_capacity(CELLS),
            edges: Vec::new(),
            edge_pos: 0,
            parent: Vec::new(),
            size: Vec::new(),
            dist: vec![0; CELLS],
            queue: Vec::with_capacity(CELLS),
            qhead: 0,
            mouse: (0, 0),
            path: Vec::new(),
            path_shown: 0,
            counter: 0,
        };
        s.reset();
        s
    }

    #[must_use]
    pub fn compatible(&self, cfg: &MazeConfig) -> bool {
        self.algorithm == cfg.algorithm && self.solver == cfg.solver
    }

    fn rand(&mut self) -> u32 {
        self.counter = self.counter.wrapping_add(1);
        hash3(self.seed, self.cycle, self.counter)
    }

    #[allow(clippy::cast_possible_truncation)]
    fn reset(&mut self) {
        self.carver = match self.algorithm {
            MazeAlgorithm::Backtracker => Carver::Backtracker,
            MazeAlgorithm::Prim => Carver::Prim,
            MazeAlgorithm::Kruskal => Carver::Kruskal,
            MazeAlgorithm::Cycle => [Carver::Backtracker, Carver::Prim, Carver::Kruskal]
                [((self.cycle.wrapping_add(self.seed)) % 3) as usize],
        };
        self.phase = Phase::Carve;
        self.phase_steps = 0;
        self.acc = 0;
        self.counter = 0;
        self.cell.fill(0);
        self.order.fill(0);
        self.carved = 0;
        self.work.clear();
        self.dist.fill(0);
        self.queue.clear();
        self.qhead = 0;
        self.path.clear();
        self.path_shown = 0;
        self.mouse = (START as u16, 0);
        match self.carver {
            Carver::Backtracker => {
                let start = (self.rand() as usize) % CELLS;
                self.mark_in(start);
                self.cell[start] |= STACKED;
                self.work.push(start as u16);
            }
            Carver::Prim => {
                let start = (self.rand() as usize) % CELLS;
                self.mark_in(start);
                self.add_frontier(start);
            }
            Carver::Kruskal => {
                let n_edges = 2 * N * (N - 1);
                self.edges = (0..n_edges as u16).collect();
                for i in (1..n_edges).rev() {
                    let j = (self.rand() as usize) % (i + 1);
                    self.edges.swap(i, j);
                }
                self.edge_pos = 0;
                self.parent = (0..CELLS as u16).collect();
                self.size = vec![1; CELLS];
                // Every cell starts as its own one-cell fragment.
                for c in 0..CELLS {
                    self.cell[c] |= IN;
                }
            }
        }
    }

    #[allow(clippy::cast_possible_truncation)]
    fn mark_in(&mut self, c: usize) {
        self.cell[c] |= IN;
        self.carved += 1;
        self.order[c] = self.carved;
    }

    fn neighbors(c: usize) -> impl Iterator<Item = usize> {
        let (x, y) = (c % N, c / N);
        [
            (x + 1 < N).then(|| c + 1),
            (y + 1 < N).then(|| c + N),
            (x > 0).then(|| c - 1),
            (y > 0).then(|| c - N),
        ]
        .into_iter()
        .flatten()
    }

    /// Open the wall between adjacent cells `a` and `b`.
    fn open(&mut self, a: usize, b: usize) {
        let (lo, hi) = if a < b { (a, b) } else { (b, a) };
        if hi == lo + 1 {
            self.cell[lo] |= EAST;
        } else {
            self.cell[lo] |= SOUTH;
        }
    }

    fn is_open(&self, a: usize, b: usize) -> bool {
        let (lo, hi) = if a < b { (a, b) } else { (b, a) };
        if hi == lo + 1 {
            self.cell[lo] & EAST != 0
        } else {
            self.cell[lo] & SOUTH != 0
        }
    }

    #[allow(clippy::cast_possible_truncation)]
    fn add_frontier(&mut self, c: usize) {
        for n in Self::neighbors(c) {
            if self.cell[n] & (IN | FRONTIER) == 0 {
                self.cell[n] |= FRONTIER;
                self.work.push(n as u16);
            }
        }
    }

    fn find(&self, mut c: usize) -> usize {
        while usize::from(self.parent[c]) != c {
            c = usize::from(self.parent[c]);
        }
        c
    }

    pub fn advance(&mut self, cfg: &MazeConfig, elapsed: usize) {
        let speed = finite_clamp(cfg.speed, 0.25, 4.0, d_speed());
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let speed_q8 = (speed * 256.0) as u32;
        for _ in 0..elapsed {
            self.tick(speed_q8);
        }
    }

    fn tick(&mut self, speed_q8: u32) {
        self.phase_steps += 1;
        let rate = match self.phase {
            Phase::Carve => RATE_CARVE,
            Phase::Solve if self.solver == MazeSolver::Mouse => RATE_MOUSE,
            Phase::Solve => RATE_SOLVE,
            Phase::Path => RATE_PATH,
            Phase::Hold | Phase::Dissolve => 0,
        };
        self.acc += rate * speed_q8 / 256;
        while self.acc >= 256 {
            self.acc -= 256;
            if !self.op() {
                self.acc = 0;
                break;
            }
        }
        match self.phase {
            Phase::Hold if self.phase_steps >= HOLD_STEPS * 256 / speed_q8.max(1) => self.enter(Phase::Dissolve),
            Phase::Dissolve if self.phase_steps >= DISSOLVE_STEPS => {
                self.cycle = self.cycle.wrapping_add(1);
                self.reset();
            }
            _ => {}
        }
    }

    fn enter(&mut self, p: Phase) {
        self.phase = p;
        self.phase_steps = 0;
        self.acc = 0;
    }

    /// One unit of work. Returns false when the phase just ended.
    #[allow(clippy::cast_possible_truncation)]
    fn op(&mut self) -> bool {
        match self.phase {
            Phase::Carve => {
                let more = match self.carver {
                    Carver::Backtracker => self.op_backtrack(),
                    Carver::Prim => self.op_prim(),
                    Carver::Kruskal => self.op_kruskal(),
                };
                if !more {
                    self.enter(Phase::Solve);
                    self.dist[START] = 1;
                    self.queue.push(START as u16);
                    self.mouse = (START as u16, 0);
                }
                more
            }
            Phase::Solve => {
                let more = if self.solver == MazeSolver::Mouse { self.op_mouse() } else { self.op_bfs() };
                if !more {
                    if self.solver == MazeSolver::Mouse {
                        // Distances for path extraction, computed at
                        // once; the mouse's visit counts are restored
                        // afterwards for the trail render.
                        let visits = std::mem::replace(&mut self.dist, vec![0; CELLS]);
                        self.queue.clear();
                        self.qhead = 0;
                        self.dist[START] = 1;
                        self.queue.push(START as u16);
                        while self.op_bfs() {}
                        self.build_path();
                        self.dist = visits;
                    } else {
                        self.build_path();
                    }
                    self.enter(Phase::Path);
                }
                more
            }
            Phase::Path => {
                self.path_shown += 1;
                if self.path_shown >= self.path.len() {
                    self.enter(Phase::Hold);
                    return false;
                }
                true
            }
            Phase::Hold | Phase::Dissolve => false,
        }
    }

    #[allow(clippy::cast_possible_truncation)]
    fn op_backtrack(&mut self) -> bool {
        let Some(&top) = self.work.last() else { return false };
        let c = usize::from(top);
        let mut opts = [0usize; 4];
        let mut n = 0;
        for nb in Self::neighbors(c) {
            if self.cell[nb] & IN == 0 {
                opts[n] = nb;
                n += 1;
            }
        }
        if n == 0 {
            self.cell[c] &= !STACKED;
            self.work.pop();
            return !self.work.is_empty();
        }
        let nb = opts[(self.rand() as usize) % n];
        self.open(c, nb);
        self.mark_in(nb);
        self.cell[nb] |= STACKED;
        self.work.push(nb as u16);
        true
    }

    fn op_prim(&mut self) -> bool {
        if self.work.is_empty() {
            return false;
        }
        let i = (self.rand() as usize) % self.work.len();
        let c = usize::from(self.work.swap_remove(i));
        self.cell[c] &= !FRONTIER;
        let mut opts = [0usize; 4];
        let mut n = 0;
        for nb in Self::neighbors(c) {
            if self.cell[nb] & IN != 0 {
                opts[n] = nb;
                n += 1;
            }
        }
        if n > 0 {
            let nb = opts[(self.rand() as usize) % n];
            self.open(c, nb);
        }
        self.mark_in(c);
        self.add_frontier(c);
        true
    }

    #[allow(clippy::cast_possible_truncation)]
    fn op_kruskal(&mut self) -> bool {
        while self.edge_pos < self.edges.len() {
            let e = usize::from(self.edges[self.edge_pos]);
            self.edge_pos += 1;
            let h_edges = (N - 1) * N;
            let (a, b) = if e < h_edges {
                let (x, y) = (e % (N - 1), e / (N - 1));
                (y * N + x, y * N + x + 1)
            } else {
                let v = e - h_edges;
                (v, v + N)
            };
            let (ra, rb) = (self.find(a), self.find(b));
            if ra == rb {
                continue; // would make a loop; free skip
            }
            // Union by size; the bigger fragment keeps its root (and
            // so its color).
            let (big, small) = if self.size[ra] >= self.size[rb] { (ra, rb) } else { (rb, ra) };
            self.parent[small] = big as u16;
            self.size[big] = self.size[big].saturating_add(self.size[small]);
            self.open(a, b);
            // Path-compress both endpoints.
            for c in [a, b] {
                let mut c = c;
                while usize::from(self.parent[c]) != big {
                    let next = usize::from(self.parent[c]);
                    self.parent[c] = big as u16;
                    c = next;
                }
            }
            self.carved += 1;
            return usize::from(self.size[big]) < CELLS;
        }
        false
    }

    #[allow(clippy::cast_possible_truncation)]
    fn op_bfs(&mut self) -> bool {
        let Some(&c) = self.queue.get(self.qhead) else { return false };
        self.qhead += 1;
        let c = usize::from(c);
        let d = self.dist[c];
        for nb in Self::neighbors(c) {
            if self.dist[nb] == 0 && self.is_open(c, nb) {
                self.dist[nb] = d + 1;
                self.queue.push(nb as u16);
            }
        }
        self.qhead < self.queue.len()
    }

    /// Right-hand wall follower: prefer turning right, then straight,
    /// left, back. Directions: 0 E, 1 S, 2 W, 3 N.
    #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap, clippy::cast_sign_loss)]
    fn op_mouse(&mut self) -> bool {
        let (c, dir) = (usize::from(self.mouse.0), self.mouse.1);
        if c == EXIT {
            return false;
        }
        for turn in [1u8, 0, 3, 2] {
            let nd = (dir + turn) % 4;
            let (x, y) = ((c % N) as i32, (c / N) as i32);
            let (nx, ny) = match nd {
                0 => (x + 1, y),
                1 => (x, y + 1),
                2 => (x - 1, y),
                _ => (x, y - 1),
            };
            if nx < 0 || ny < 0 || nx >= N as i32 || ny >= N as i32 {
                continue;
            }
            let nb = ny as usize * N + nx as usize;
            if self.is_open(c, nb) {
                self.mouse = (nb as u16, nd);
                self.dist[nb] = self.dist[nb].saturating_add(1);
                return nb != EXIT;
            }
        }
        false
    }

    #[allow(clippy::cast_possible_truncation)]
    fn build_path(&mut self) {
        self.path.clear();
        let mut c = EXIT;
        if self.dist[c] == 0 {
            return;
        }
        self.path.push(c as u16);
        while c != START {
            let d = self.dist[c];
            let Some(nb) = Self::neighbors(c).find(|&nb| self.dist[nb] + 1 == d && self.is_open(c, nb)) else {
                break;
            };
            c = nb;
            self.path.push(c as u16);
        }
        self.path.reverse();
    }
}

/* ─── render ───────────────────────────────────────────────────── */

fn ramp(p: MazePalette, t: u32) -> C3 {
    let t = t & 0xff;
    match p {
        MazePalette::Rainbow => hue(t),
        MazePalette::Ice => {
            if t < 128 {
                lerp([20, 60, 255], [30, 220, 255], t * 2)
            } else {
                lerp([30, 220, 255], [220, 255, 255], (t - 128) * 2)
            }
        }
        MazePalette::Ember => {
            if t < 128 {
                lerp([200, 20, 10], [255, 120, 10], t * 2)
            } else {
                lerp([255, 120, 10], [255, 230, 120], (t - 128) * 2)
            }
        }
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
pub fn render<D>(state: &State, cfg: &MazeConfig, canvas: &mut D) -> Result<(), D::Error>
where
    D: DrawTarget<Color = Rgb888> + OriginDimensions,
{
    let s = state;
    let pal = cfg.palette;
    let max_d = s.dist.iter().copied().max().unwrap_or(1).max(1);
    let path_cells = &s.path[..s.path_shown.min(s.path.len())];
    let mut on_path = [false; CELLS];
    for &c in path_cells {
        on_path[usize::from(c)] = true;
    }

    // Per-cell color for the current phase.
    let mut col = [[0u8; 3]; CELLS];
    for c in 0..CELLS {
        let f = s.cell[c];
        if f & IN == 0 {
            if f & FRONTIER != 0 {
                col[c] = [40, 40, 50];
            }
            continue;
        }
        let maze_dim = [34, 38, 52];
        col[c] = match s.phase {
            Phase::Carve => {
                if s.carver == Carver::Kruskal {
                    let root = s.find(c);
                    let solo = s.size[root] == 1;
                    if solo { [22, 22, 30] } else { scale(ramp(pal, hash2(root as u32, 5)), 150) }
                } else {
                    let o = u32::from(s.order[c]);
                    let base = scale(ramp(pal, o * 256 / CELLS as u32), 110);
                    if f & STACKED != 0 { scale(ramp(pal, o * 256 / CELLS as u32), 220) } else { base }
                }
            }
            Phase::Solve | Phase::Path | Phase::Hold | Phase::Dissolve => {
                let d = u32::from(s.dist[c]);
                let lit = if s.solver == MazeSolver::Mouse {
                    let trail = if s.phase == Phase::Solve { 120 + d.min(4) * 30 } else { 60 };
                    if d > 0 { scale([255, 170, 60], trail) } else { maze_dim }
                } else if d > 0 {
                    let wave = ramp(pal, d * 230 / u32::from(max_d));
                    if s.phase == Phase::Solve { wave } else { scale(wave, 70) }
                } else {
                    maze_dim
                };
                if on_path[c] { [255, 205, 60] } else { lit }
            }
        };
    }
    // Heads: carve head / BFS frontier / mouse.
    if s.phase == Phase::Carve && s.carver == Carver::Backtracker {
        if let Some(&top) = s.work.last() {
            col[usize::from(top)] = [255, 255, 255];
        }
    }
    if s.phase == Phase::Solve {
        if s.solver == MazeSolver::Mouse {
            col[usize::from(s.mouse.0)] = [255, 255, 255];
        } else {
            for &q in &s.queue[s.qhead..] {
                col[usize::from(q)] = lerp(col[usize::from(q)], [255, 255, 255], 170);
            }
        }
    }
    if s.phase == Phase::Path {
        if let Some(&tip) = path_cells.last() {
            col[usize::from(tip)] = [255, 255, 255];
        }
    }

    let mut fr = Frame::new();
    for cy in 0..N {
        for cx in 0..N {
            let c = cy * N + cx;
            let (px, py) = (1 + 2 * cx as i32, 1 + 2 * cy as i32);
            fr.set(px, py, col[c]);
            if s.cell[c] & EAST != 0 && cx + 1 < N {
                fr.set(px + 1, py, pick(col[c], col[c + 1]));
            }
            if s.cell[c] & SOUTH != 0 && cy + 1 < N {
                fr.set(px, py + 1, pick(col[c], col[c + N]));
            }
        }
    }
    // Entrance / exit doors once the maze exists.
    if s.phase != Phase::Carve {
        fr.set(0, 1, [255, 255, 255]);
        fr.set(62, 61, [255, 205, 60]);
    }
    if s.phase == Phase::Dissolve {
        let gone = s.phase_steps * 256 / DISSOLVE_STEPS;
        for i in 0..fr.px.len() {
            if (hash2(i as u32, s.cycle) >> 24) < gone {
                fr.px[i] = [0; 3];
            }
        }
    }
    fr.flush_lit(canvas)
}

/// Passage pixel between two cells: the brighter of the two, so
/// frontiers and paths read as continuous strokes.
fn pick(a: C3, b: C3) -> C3 {
    let sum = |c: C3| u32::from(c[0]) + u32::from(c[1]) + u32::from(c[2]);
    if sum(a) >= sum(b) { a } else { b }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_until_solved(algorithm: MazeAlgorithm, solver: MazeSolver) -> State {
        let cfg = MazeConfig { algorithm, solver, ..Default::default() };
        let mut s = State::new(&cfg, 42);
        for _ in 0..20_000 {
            s.advance(&cfg, 1);
            if s.phase == Phase::Hold {
                return s;
            }
        }
        panic!("{algorithm:?}/{solver:?} never reached Hold (phase {:?})", s.phase);
    }

    #[test]
    fn every_carver_makes_a_perfect_maze_and_solves_it() {
        for algorithm in [MazeAlgorithm::Backtracker, MazeAlgorithm::Prim, MazeAlgorithm::Kruskal] {
            for solver in [MazeSolver::Flood, MazeSolver::Mouse] {
                let s = run_until_solved(algorithm, solver);
                // Perfect maze = spanning tree: exactly CELLS-1 passages.
                let passages: u32 = s.cell.iter().map(|f| u32::from(f & EAST != 0) + u32::from(f & SOUTH != 0)).sum();
                assert_eq!(passages as usize, CELLS - 1, "{algorithm:?}");
                assert_eq!(s.path.first(), Some(&(START as u16)));
                assert_eq!(s.path.last(), Some(&(EXIT as u16)));
                for w in s.path.windows(2) {
                    assert!(s.is_open(usize::from(w[0]), usize::from(w[1])), "path crosses a wall");
                }
            }
        }
    }

    #[test]
    fn cycles_restart_with_a_fresh_maze() {
        let cfg = MazeConfig { speed: 4.0, ..Default::default() };
        let mut s = State::new(&cfg, 7);
        let first_cycle = s.cycle;
        for _ in 0..40_000 {
            s.advance(&cfg, 1);
        }
        assert!(s.cycle > first_cycle + 1, "maze never cycled");
    }
}
