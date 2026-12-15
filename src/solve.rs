//! Deadline-bound search. Only repaired, strictly checked placements can win.
//! Sparrow polls cancellation cooperatively. Keep the final I/O reserve even
//! if construction stalls, and recheck shutdown latency on larger instances.
use crate::{
    Instance, Placement, Solution,
    engine::{StripJob, StripResult, solve_strip},
    geom::{Bounds, rotate},
    io::emit,
    pitch, shelf,
    validate::{Mode, repair, validate},
};
use sparrow::consts::{DEFAULT_COMPRESS_TIME_RATIO, DEFAULT_EXPLORE_TIME_RATIO};
use std::{
    panic::catch_unwind,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Strategy {
    A,
    B,
    Ab,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Warm {
    Stack,
    Squeeze,
    Tiling,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum ShrinkPlan {
    Shortest,
    MinNeed,
}

#[derive(Debug, Default)]
pub struct Progress {
    pub phase: &'static str,
    pub best_n: usize,
}

#[derive(Clone, Debug, clap::Args)]
pub struct Options {
    #[arg(skip)]
    pub progress: Option<Arc<Mutex<Progress>>>,
    #[arg(long, default_value_t = Options::default().deadline)]
    pub deadline: f64,
    #[arg(long, value_enum, default_value_t = Options::default().strategy)]
    pub strategy: Strategy,
    #[arg(long, default_value_t = Options::default().threads)]
    pub threads: usize,
    #[arg(long, default_value_t = Options::default().lane_workers)]
    pub lane_workers: usize,
    #[arg(long, default_value_t = Options::default().cell_secs)]
    pub cell_secs: f64,
    #[arg(long, default_value_t = Options::default().max_k)]
    pub max_k: usize,
    #[arg(long, default_value_t = Options::default().double)]
    pub double: usize,
    #[arg(long, default_value_t = Options::default().double_secs)]
    pub double_secs: f64,
    #[arg(long, action = clap::ArgAction::Set, default_value_t = Options::default().shrink)]
    pub shrink: bool,
    #[arg(long, value_enum, default_value_t = Options::default().shrink_plan)]
    pub shrink_plan: ShrinkPlan,
    #[arg(long, default_value_t = Options::default().shrink_secs)]
    pub shrink_secs: f64,
    #[arg(long, action = clap::ArgAction::Set, default_value_t = Options::default().pitch)]
    pub pitch: bool,
    #[arg(long, value_enum, default_value_t = Options::default().warm)]
    pub warm: Warm,
    #[arg(long, default_value_t = Options::default().jump_secs)]
    pub jump_secs: f64,
    /// Cap each race attempt and stop on a missed next set. Zero skips the race.
    #[arg(long)]
    pub race_secs: Option<f64>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            progress: None,
            deadline: 100.,
            strategy: Strategy::Ab,
            threads: 8,
            lane_workers: StripJob::default().workers,
            cell_secs: 25.,
            max_k: 4,
            double: 0,
            double_secs: 10.,
            shrink: false,
            shrink_plan: ShrinkPlan::Shortest,
            shrink_secs: 20.,
            pitch: true,
            warm: Warm::Stack,
            jump_secs: 15.,
            race_secs: None,
        }
    }
}

impl Options {
    /// Contest configuration chosen on 2026-12-15 from bench runs t1/t2/t3
    /// (`results/t3_x9_r0_cell35.csv`). CLI defaults stay unchanged.
    pub fn contest() -> Self {
        Self {
            deadline: 110.,
            double: 2,
            race_secs: Some(0.),
            cell_secs: 35.,
            ..Self::default()
        }
    }

    fn publish(&self, phase: &'static str, best_n: usize) {
        if let Some(progress) = &self.progress {
            *progress.lock().unwrap() = Progress { phase, best_n };
        }
    }

    fn lanes(&self) -> usize {
        (self.threads.saturating_sub(1) / self.lane_workers).max(1)
    }
}

// Search moves its one reference into Outcome. Engine lanes and before()
// workers acquire their own before spawn, including late starts and panics.
#[derive(Debug, Default)]
pub struct LiveLanes(Arc<()>);

impl LiveLanes {
    pub fn count(&self) -> usize {
        Arc::strong_count(&self.0) - 1
    }
}

#[derive(Debug)]
pub struct Outcome {
    pub solution: Solution,
    pub shelf_n: usize,
    pub b_n: usize,
    pub final_n: usize,
    pub attempts: u64,
    pub best_ms: u64,
    pub trace: Vec<TraceEvent>,
    pub live_lanes: LiveLanes,
}

#[derive(Debug)]
pub struct TraceEvent {
    pub ms: u64,
    pub phase: &'static str,
    pub n: usize,
}

pub fn format_trace(trace: &[TraceEvent]) -> String {
    trace
        .iter()
        .map(|e| format!("{}:{}@{}", e.phase, e.n, e.ms))
        .collect::<Vec<_>>()
        .join(";")
}

struct BestStore(Mutex<Best>);

struct Best {
    n: usize,
    solution: Solution,
    start: Instant,
    trace: Vec<TraceEvent>,
}

impl Best {
    fn record(&mut self, phase: &'static str) {
        self.trace.push(TraceEvent {
            ms: self.start.elapsed().as_millis() as u64,
            phase,
            n: self.n,
        });
    }
}

// Validation and repair have no cancellation API. Bound the caller's wait
// and keep late results isolated from the store, just like engine lanes.
fn before<T: Send + 'static>(
    cutoff: Instant,
    live_lanes: &LiveLanes,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    if Instant::now() >= cutoff {
        return None;
    }
    let (tx, rx) = mpsc::channel();
    let lane = live_lanes.0.clone();
    thread::spawn(move || {
        let _lane = lane;
        if Instant::now() < cutoff {
            let _ = tx.send(work());
        }
    });
    let wait = cutoff.saturating_duration_since(Instant::now());
    match rx.recv_timeout(wait) {
        Ok(value) => (Instant::now() < cutoff).then_some(value),
        Err(mpsc::RecvTimeoutError::Timeout) => None,
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            eprintln!("hpfn: worker stopped before returning a result");
            None
        }
    }
}

fn checked(inst: &Instance, mut sol: Solution) -> Result<(usize, Solution), String> {
    let mut report = validate(inst, &emit(inst, &sol), Mode::Strict)?;
    if report.ne > 0 {
        sol = repair(inst, &sol, Mode::Strict)?;
        report = validate(inst, &emit(inst, &sol), Mode::Strict)?;
    }
    if report.ne > 0 {
        return Err(format!("strict validation failed: {:?}", report.violations));
    }
    Ok((report.n_valid, sol))
}

impl BestStore {
    fn new(start: Instant, n: usize, solution: Solution) -> Self {
        let mut best = Best {
            n,
            solution,
            start,
            trace: Vec::new(),
        };
        best.record("shelf");
        Self(Mutex::new(best))
    }

    fn mark(&self, phase: &'static str) {
        self.0.lock().unwrap().record(phase);
    }

    fn offer(&self, phase: &'static str, (n, solution): (usize, Solution)) -> bool {
        let mut best = self.0.lock().unwrap();
        if n <= best.n {
            return false;
        }
        best.n = n;
        best.solution = solution;
        // Timestamp inside the update lock so competing offers stay in order.
        best.record(phase);
        true
    }
}

fn bounds(inst: &Instance, p: &Placement) -> Bounds {
    let piece = &inst.types[p.type_idx];
    if let Some(r) = piece.radius {
        return Bounds {
            lo: [-r, -r],
            hi: [r, r],
        };
    }
    let rot = p.theta.sin_cos();
    Bounds::of(piece.verts.iter().map(|&v| rotate(v, rot)))
}

pub(crate) fn extent(inst: &Instance, sol: &Solution) -> (f64, f64) {
    if sol.placements.is_empty() {
        return (0., 0.);
    }
    sol.placements
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
            let b = bounds(inst, p);
            (lo.min(p.tx + b.lo[0]), hi.max(p.tx + b.hi[0]))
        })
}

fn boxed_gap() -> f64 {
    // Guard against rounding both translations to ten decimal places.
    StripJob::default().min_sep + 1e-9
}

// The area bound ignores spacing and can reach billions for tiny circles.
// Up to 12 cells (8 cold + 4 doubled) give 24 variants and 240,024 pitch DP slots.
// Keep n_max intact for reporting. Revisit the cap if larger plans are needed.
pub(crate) const PLAN_CAP: usize = 10_000;

pub(crate) fn plan_table<T: Copy>(limit: usize, width: usize, initial: T) -> Option<Vec<T>> {
    let slots = limit.checked_add(1)?.checked_mul(width)?;
    let mut table = Vec::new();
    table.try_reserve_exact(slots).ok()?;
    table.resize(slots, initial);
    Some(table)
}

// Index by value, retaining the shortest exact f64 length for each count.
// Each cell can be used again, including after an unreachable smaller count.
fn knapsack(cells: &[(f64, usize)], capacity: f64, limit: usize) -> Vec<usize> {
    let gap = boxed_gap();
    let limit = limit.min(PLAN_CAP);
    let Some(mut table) = plan_table(limit, 1, (f64::INFINITY, 0usize)) else {
        return Vec::new();
    };
    table[0].0 = 0.;
    let mut best = 0;
    for n in 1..=limit {
        for (i, &(length, k)) in cells.iter().enumerate() {
            if k <= n {
                let next = table[n - k].0 + (length + gap);
                if next <= capacity && next < table[n].0 {
                    table[n] = (next, i);
                    best = n;
                }
            }
        }
    }
    let mut plan = Vec::new();
    if plan.try_reserve_exact(best).is_err() {
        return plan;
    }
    while best > 0 {
        let i = table[best].1;
        plan.push(i);
        best -= cells[i].1;
    }
    plan
}

#[derive(Default)]
struct Cells {
    weights: Vec<(f64, usize)>,
    solutions: Vec<Solution>,
    variants: Vec<(usize, f64)>,
    pitches: Vec<Vec<f64>>,
}

impl Cells {
    // Rotated pitch variants follow the boxed cells and have no weight index.
    fn boxed_copy(&self) -> Self {
        Self {
            weights: self.weights.clone(),
            solutions: self.solutions[..self.weights.len()].to_vec(),
            ..Self::default()
        }
    }

    fn add(&mut self, inst: &Instance, k: usize, cell: Solution) {
        let (lo, hi) = extent(inst, &cell);
        self.weights.push((hi - lo, k));
        self.solutions.push(cell);
    }

    fn boxed(&self, inst: &Instance, cutoff: Instant) -> Option<Solution> {
        let capacity = inst.l + boxed_gap();
        let plan = knapsack(&self.weights, capacity, inst.n_max());
        (Instant::now() < cutoff).then(|| tile(inst, &self.solutions, &plan))
    }

    fn prepare_pitch(&mut self, inst: &Instance, cutoff: Instant) -> Option<()> {
        // Keep the original indices for the boxed plan. The race reuses the
        // same directed pitches for every exact target, including jumps.
        let count = self.weights.len();
        for i in 0..count {
            if Instant::now() >= cutoff {
                return None;
            }
            self.solutions
                .push(pitch::rotate_cell(inst, &self.solutions[i]));
        }
        self.variants = self
            .solutions
            .iter()
            .zip(self.weights.iter().cycle())
            .map(|(cell, &(_, k))| {
                let (lo, hi) = extent(inst, cell);
                (k, hi - lo)
            })
            .collect();
        self.pitches = pitch::matrix(inst, &self.solutions, StripJob::default().min_sep, cutoff)?;
        Some(())
    }

    fn pitched(&self, inst: &Instance, cutoff: Instant) -> Option<Solution> {
        let seq = pitch::plan(&self.variants, &self.pitches, inst.l, inst.n_max());
        (Instant::now() < cutoff)
            .then(|| pitch::tile_pitched(inst, &self.solutions, &seq, &self.pitches))
    }

    // Transfer the cache with the work. Only a completed candidate can
    // return it to the race, so partial pitch matrices are never visible.
    fn evaluate(
        &mut self,
        inst: &Arc<Instance>,
        pitch: bool,
        cutoff: Instant,
        live_lanes: &LiveLanes,
    ) -> Result<Option<(usize, Solution)>, String> {
        let mut cells = std::mem::take(self);
        let inst = inst.clone();
        let result = before(cutoff, live_lanes, move || {
            let sol = if pitch {
                cells.prepare_pitch(&inst, cutoff)?;
                cells.pitched(&inst, cutoff)?
            } else {
                cells.boxed(&inst, cutoff)?
            };
            (Instant::now() < cutoff).then(|| (checked(&inst, sol), cells))
        });
        let Some((candidate, cells)) = result.flatten() else {
            return Ok(None);
        };
        *self = cells;
        candidate.map(Some)
    }

    fn best_tiling(
        &mut self,
        inst: &Arc<Instance>,
        use_pitch: bool,
        cutoff: Instant,
        live_lanes: &LiveLanes,
    ) -> Result<Option<(usize, Solution)>, String> {
        let Some(boxed) = self.evaluate(inst, false, cutoff, live_lanes)? else {
            return Ok(None);
        };
        if use_pitch {
            let Some(pitched) = self.evaluate(inst, true, cutoff, live_lanes)? else {
                return Ok(Some(boxed));
            };
            // Experiment log: per-variant width vs best pitch, and both tilings.
            if std::env::var_os("HPFN_DEBUG").is_some() {
                for (v, &(k, w)) in self.variants.iter().enumerate() {
                    let best = self.pitches.iter().map(|row| row[v]).fold(f64::INFINITY, f64::min);
                    eprintln!("hpfn-debug: variant {v} k={k} width={w:.1} self_pitch={:.1} best_in={best:.1}", self.pitches[v][v]);
                }
                eprintln!("hpfn-debug: boxed n={} len={:.1}; pitched n={} len={:.1}", boxed.0, extent(inst, &boxed.1).1, pitched.0, extent(inst, &pitched.1).1);
            }
            if pitched.0 >= boxed.0 {
                return Ok(Some(pitched));
            }
        }
        Ok(Some(boxed))
    }

    fn warm_tiling(&self, inst: &Instance, target: usize) -> Option<Solution> {
        if self.pitches.is_empty() {
            let seq = exact_plan(&self.weights, target)?;
            Some(tile(inst, &self.solutions, &seq))
        } else {
            let seq = pitch::exact_plan(&self.variants, &self.pitches, target)?;
            Some(pitch::tile_pitched(
                inst,
                &self.solutions,
                &seq,
                &self.pitches,
            ))
        }
    }
}

fn exact_plan(cells: &[(f64, usize)], target: usize) -> Option<Vec<usize>> {
    if cells.is_empty() || target > PLAN_CAP {
        return None;
    }
    // Without a capacity limit the best reachable count can still be below target.
    let plan = knapsack(cells, f64::INFINITY, target);
    let count = plan.iter().map(|&i| cells[i].1).sum::<usize>();
    (count == target).then_some(plan)
}

fn tile(inst: &Instance, cells: &[Solution], plan: &[usize]) -> Solution {
    let mut sol = Solution::default();
    let gap = boxed_gap();
    let mut left = 0.;
    let mut offset = 0;
    for &i in plan {
        let cell = &cells[i];
        let (min, max) = extent(inst, cell);
        let dx = left - min;
        let mut count = 0;
        for p in &cell.placements {
            count = count.max(p.set_id);
            sol.placements.push(Placement {
                tx: p.tx + dx,
                set_id: p.set_id + offset,
                ..*p
            });
        }
        offset += count;
        left += (max - min) + gap;
    }
    sol
}

fn warm_start(
    inst: &Instance,
    best: &Solution,
    shelf: &Solution,
    n: usize,
    target: usize,
) -> Option<Vec<Placement>> {
    let template = if shelf.placements.is_empty() {
        best
    } else {
        shelf
    };
    if template.placements.is_empty() {
        return None;
    }
    let mut poses = best.placements.clone();
    let gap = StripJob::default().min_sep + 0.001;
    let mut x = extent(inst, best).1 + gap;
    let mut y = gap;
    let mut width: f64 = 0.;
    for id in n + 1..=target {
        for p in template.placements.iter().filter(|p| p.set_id == 1) {
            let b = bounds(inst, p);
            let [w, h] = b.size();
            if y + h + gap > inst.w {
                x += width + gap;
                width = 0.;
                y = gap.min((inst.w - h).max(0.) / 2.);
            }
            poses.push(Placement {
                set_id: id as u32,
                tx: x - b.lo[0],
                ty: y - b.lo[1],
                ..*p
            });
            width = width.max(w);
            y += h + gap;
        }
    }
    // A loose incumbent can leave room even for the extra columns.
    let shift = (inst.l + gap - (x + width)).max(0.);
    for p in &mut poses[best.placements.len()..] {
        p.tx += shift;
    }
    Some(poses)
}

fn squeeze(inst: &Instance, mut sol: Solution) -> Option<Vec<Placement>> {
    let right = extent(inst, &sol).1;
    let scale = if right > inst.l { inst.l / right } else { 1. };
    for p in &mut sol.placements {
        let b = bounds(inst, p);
        let (lo, hi) = (-b.lo[0], inst.l - b.hi[0]);
        // Raw strip cells can contain poses that no horizontal shift can fit.
        if lo > hi || p.ty + b.lo[1] < 0. || p.ty + b.hi[1] > inst.w {
            return None;
        }
        if right > inst.l {
            p.tx = (p.tx * scale).clamp(lo, hi);
        }
        if p.tx + b.lo[0] < 0. || p.tx + b.hi[0] > inst.l {
            return None;
        }
    }
    Some(sol.placements)
}

fn double_source(weights: &[(f64, usize)]) -> Option<usize> {
    (0..weights.len()).min_by(|&a, &b| {
        let (wa, ka) = weights[a];
        let (wb, kb) = weights[b];
        (wa / ka as f64)
            .total_cmp(&(wb / kb as f64))
            .then_with(|| kb.cmp(&ka))
    })
}

// Reserve time for tiling, pitch and the race at admission. Once admitted,
// a level drains like the cold batch, even if Sparrow exceeds its budget.
const DOUBLE_RESERVE: Duration = Duration::from_secs(15);

fn double_has_time(left: Duration, secs: f64) -> bool {
    Duration::try_from_secs_f64(secs)
        .ok()
        .and_then(|duration| duration.checked_add(DOUBLE_RESERVE))
        .is_some_and(|required| left >= required)
}

fn double_improves(warm: f64, width: f64) -> bool {
    width < warm - 1e-6
}

// Check inside the lane so validation also respects the receive cutoff.
// Repair could drop sets and invalidate the next level's warm start.
fn checked_double(inst: &Instance, k: usize, strip: StripResult) -> Result<StripResult, String> {
    let mut region = Solution {
        placements: strip.placements,
    };
    // A strip's horizontal origin is arbitrary. Preserve all relative poses.
    let (lo, _) = extent(inst, &region);
    for p in &mut region.placements {
        p.tx -= lo;
    }
    let report = validate(inst, &emit(inst, &region), Mode::Strict)?;
    if report.ne != 0 || report.n_valid != k {
        return Err(format!(
            "invalid doubled region: expected {k} sets, got {} valid and {} invalid",
            report.n_valid, report.ne
        ));
    }
    Ok(StripResult {
        placements: region.placements,
        ..strip
    })
}

fn double_winner(inst: &Instance, results: Vec<(usize, StripResult)>) -> Option<(f64, Solution)> {
    results
        .into_iter()
        .map(|(lane, strip)| {
            let region = Solution {
                placements: strip.placements,
            };
            let (lo, hi) = extent(inst, &region);
            (hi - lo, lane, region)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)))
        .map(|(width, _, region)| (width, region))
}

// Exact plans for a positive target contain at least one cell.
fn shrink_source(weights: &[(f64, usize)], plan: &[usize]) -> (usize, usize) {
    let mut repeats = vec![0; weights.len()];
    for &i in plan {
        repeats[i] += 1;
    }
    let t = *plan
        .iter()
        .max_by_key(|&&i| (repeats[i], weights[i].1, std::cmp::Reverse(i)))
        .unwrap();
    (t, repeats[t])
}

struct ShrinkCandidate {
    plan: Vec<usize>,
    source: usize,
    repeats: usize,
    total: f64,
    need: f64,
    alt: bool,
}

impl ShrinkCandidate {
    fn new(weights: &[(f64, usize)], plan: Vec<usize>, length: f64, alt: bool) -> Self {
        let gap = boxed_gap();
        let total = plan.iter().map(|&i| weights[i].0 + gap).sum::<f64>() - gap;
        // The remainder can reuse the prefix cell or outnumber it.
        let (source, repeats) = shrink_source(weights, &plan);
        Self {
            plan,
            source,
            repeats,
            total,
            need: (total - length) / repeats as f64,
            alt,
        }
    }

    fn precedes(&self, other: &Self, weights: &[(f64, usize)], length: f64) -> bool {
        let score = |c: &Self| c.need / weights[c.source].0;
        match (self.total <= length, other.total <= length) {
            (true, false) => return true,
            (false, true) => return false,
            (true, true) => std::cmp::Ordering::Equal,
            (false, false) => score(self).total_cmp(&score(other)),
        }
        .then_with(|| self.total.total_cmp(&other.total))
        .then_with(|| self.source.cmp(&other.source))
        .is_lt()
    }
}

fn shrink_copies(q: usize) -> std::ops::RangeInclusive<usize> {
    q.saturating_sub(2).max(1)..=q
}

// Keep shortest as the default pending the benchmark. Count duplicates, but
// replace only on a strict improvement so generation order breaks full ties.
fn select_shrink_plan(
    weights: &[(f64, usize)],
    target: usize,
    length: f64,
    mode: ShrinkPlan,
) -> Option<(ShrinkCandidate, usize)> {
    let mut best = ShrinkCandidate::new(weights, exact_plan(weights, target)?, length, false);
    let mut count = 1;
    if mode == ShrinkPlan::MinNeed {
        for (t, &(_, k)) in weights.iter().enumerate() {
            for c in shrink_copies(target / k) {
                let Some(rest) = exact_plan(weights, target - c * k) else {
                    continue;
                };
                let mut plan = vec![t; c];
                plan.extend(rest);
                let candidate = ShrinkCandidate::new(weights, plan, length, true);
                count += 1;
                if candidate.precedes(&best, weights, length) {
                    best = candidate;
                }
            }
        }
    }
    Some((best, count))
}

fn shrink_time(opts: &Options, left: Duration) -> Option<f64> {
    let reserve = if opts.strategy == Strategy::Ab {
        10.
    } else {
        0.
    };
    let secs = opts.shrink_secs.min(left.as_secs_f64() - reserve);
    (secs >= 3.).then_some(secs)
}

type Engine = fn(&Instance, &StripJob) -> Result<StripResult, String>;

struct Search<'a> {
    inst: Arc<Instance>,
    opts: &'a Options,
    cells: Arc<Cells>,
    engine: Engine,
    live_lanes: LiveLanes,
    cancel: Arc<AtomicBool>,
    attempt: Arc<Mutex<Arc<AtomicBool>>>,
    stop: Instant,
    drain_until: Instant,
}

impl Search<'_> {
    fn stopped(&self) -> bool {
        self.cancel.load(Ordering::Acquire) || Instant::now() >= self.stop
    }

    // Refill a slot only after its engine call exits. Drain a winning race
    // before dispatching another, so even cancelled jobs count against budget.
    fn batch(
        &self,
        count: usize,
        check_region: bool,
        make: impl Fn(usize) -> StripJob,
        mut receive: impl FnMut(usize, StripResult) -> Result<(), String>,
    ) -> Result<bool, String> {
        let (tx, rx) = mpsc::channel();
        let mut next = 0;
        let mut running = 0;
        let mut rejected = false;
        loop {
            while next < count && running < self.opts.lanes() && !self.stopped() {
                let i = next;
                next += 1;
                let job = make(i);
                let inst = self.inst.clone();
                let engine = self.engine;
                let sender = tx.clone();
                let lane = self.live_lanes.0.clone();
                thread::spawn(move || {
                    let result = catch_unwind(|| {
                        let strip = engine(&inst, &job)?;
                        if check_region {
                            checked_double(&inst, job.n_sets as usize, strip)
                        } else {
                            Ok(strip)
                        }
                    })
                    .unwrap_or_else(|_| Err("lane panicked".into()));
                    // Receiving the last result must also observe the lane as idle.
                    drop(lane);
                    let _ = sender.send((i, result));
                });
                running += 1;
            }
            if running == 0 {
                return Ok(rejected);
            }
            let wait = self.drain_until.saturating_duration_since(Instant::now());
            let Ok((i, result)) = rx.recv_timeout(wait) else {
                eprintln!("hpfn: {running} lane(s) still draining at I/O cutoff");
                self.cancel.store(true, Ordering::Release);
                return Ok(rejected);
            };
            running -= 1;
            match result {
                Ok(strip) => receive(i, strip)?,
                Err(e) => {
                    rejected |= e.starts_with("warm start:");
                    eprintln!("hpfn: lane {i}: {e}");
                }
            }
        }
    }

    // Opt-in experiment pending benchmarks. Keep every improvement for the
    // tilers, but only the latest winner can seed the next level.
    fn double_cells(&self, cells: &mut Cells) -> Result<(), String> {
        let Some(mut src) = double_source(&cells.weights) else {
            return Ok(());
        };
        let secs = self.opts.double_secs;
        for level in 1..=self.opts.double {
            let k = 2 * cells.weights[src].1;
            if k > self.inst.n_max() || self.stopped() {
                break;
            }
            let warm = tile(&self.inst, &cells.solutions, &[src, src]);
            let (lo, hi) = extent(&self.inst, &warm);
            let width = hi - lo;
            let left = self.stop.saturating_duration_since(Instant::now());
            if width > self.inst.l || !double_has_time(left, secs) {
                break;
            }

            let mut results = Vec::new();
            let dispatched = std::cell::Cell::new(false);
            self.batch(
                self.opts.lanes(),
                true,
                |lane| {
                    dispatched.set(true);
                    StripJob {
                        n_sets: k as u32,
                        warm_start: Some(warm.placements.clone()),
                        explore_secs: secs * f64::from(DEFAULT_EXPLORE_TIME_RATIO),
                        compress_secs: secs * f64::from(DEFAULT_COMPRESS_TIME_RATIO),
                        workers: self.opts.lane_workers,
                        seed: lane as u64 + 1 + 100 * level as u64,
                        cancel: self.cancel.clone(),
                        target_length: None,
                        ..Default::default()
                    }
                },
                |lane, strip| {
                    results.push((lane, strip));
                    Ok(())
                },
            )?;
            let winner = double_winner(&self.inst, results);
            let accepted = winner
                .as_ref()
                .is_some_and(|&(w, _)| double_improves(width, w));
            if dispatched.get() && std::env::var_os("HPFN_DEBUG").is_some() {
                let (best, per_set) = match &winner {
                    Some((w, _)) => (w.to_string(), (w / k as f64).to_string()),
                    None => ("none".into(), "none".into()),
                };
                eprintln!(
                    "hpfn-debug: double level={level} k={k} warm={width} best={best} per_set={per_set} accepted={accepted}"
                );
            }
            let Some((_, region)) = winner.filter(|_| accepted) else {
                break;
            };
            src = cells.weights.len();
            cells.add(&self.inst, k, region);
        }
        Ok(())
    }

    fn cells(&mut self) -> Result<Option<(usize, Solution)>, String> {
        let mut cells = Cells::default();
        self.batch(
            self.opts.max_k,
            false,
            |i| {
                let secs = self.opts.cell_secs;
                StripJob {
                    n_sets: i as u32 + 1,
                    explore_secs: secs * f64::from(DEFAULT_EXPLORE_TIME_RATIO),
                    compress_secs: secs * f64::from(DEFAULT_COMPRESS_TIME_RATIO),
                    workers: self.opts.lane_workers,
                    cancel: self.cancel.clone(),
                    ..Default::default()
                }
            },
            |i, strip| {
                cells.add(
                    &self.inst,
                    i + 1,
                    Solution {
                        placements: strip.placements,
                    },
                );
                Ok(())
            },
        )?;
        if self.opts.double > 0 {
            self.double_cells(&mut cells)?;
        }
        let winner = cells.best_tiling(
            &self.inst,
            self.opts.pitch,
            self.drain_until,
            &self.live_lanes,
        )?;
        if self.opts.warm == Warm::Tiling || self.opts.shrink {
            self.cells = Arc::new(cells);
        }
        Ok(winner)
    }

    // Opt-in pending benchmark results. Only a checked gain advances the
    // private boxed plan. The race keeps the original tiling and pitch cache.
    fn shrink(&self, cells: &Cells, best: &BestStore) -> Result<(), String> {
        let mut work = cells.boxed_copy();
        let mut round = 0;
        let debug = std::env::var_os("HPFN_DEBUG").is_some();
        let limit = self.inst.n_max().min(PLAN_CAP);
        loop {
            let n = best.0.lock().unwrap().n;
            let target = n + 1;
            let skip = |reason: &str| {
                if debug {
                    eprintln!("hpfn-debug: shrink skip target={target} reason={reason}");
                }
                Ok(())
            };
            if self.stopped() {
                return skip("stopped");
            }
            if n >= limit {
                return skip("at-limit");
            }
            let Some((choice, count)) =
                select_shrink_plan(&work.weights, target, self.inst.l, self.opts.shrink_plan)
            else {
                return skip("no-plan");
            };
            let mut plan = choice.plan;
            let debug_suffix = || match self.opts.shrink_plan {
                ShrinkPlan::Shortest => String::new(),
                ShrinkPlan::MinNeed => {
                    let kind = if choice.alt { "alt" } else { "shortest" };
                    format!(" plan={kind} cands={count}")
                }
            };
            let retile = |cells: &Cells, plan: &[usize]| {
                let inst = self.inst.clone();
                let sol = tile(&inst, &cells.solutions, plan);
                let Some(Ok(candidate)) = before(self.drain_until, &self.live_lanes, move || {
                    checked(&inst, sol)
                }) else {
                    return false;
                };
                candidate.0 == target && !self.stopped() && best.offer("shrink", candidate)
            };
            if choice.total <= self.inst.l {
                let accepted = retile(&work, &plan);
                if debug {
                    eprintln!(
                        "hpfn-debug: shrink direct target={target} accepted={accepted}{}",
                        debug_suffix()
                    );
                }
                if !accepted {
                    return Ok(());
                }
                self.opts.publish("shrink", target);
                continue;
            }

            let (t, m) = (choice.source, choice.repeats);
            let (width, k) = work.weights[t];
            let need = choice.need;
            if need > 0.03 * width {
                return skip("need-too-large");
            }
            let source = &work.solutions[t];
            let (lo, _) = extent(&self.inst, source);
            let left = self.stop.saturating_duration_since(Instant::now());
            let Some(secs) = shrink_time(self.opts, left) else {
                return skip("no-time");
            };
            let cancel = Arc::new(AtomicBool::new(false));
            *self.attempt.lock().unwrap() = cancel.clone();
            let mut winner = None;
            let dispatched = std::cell::Cell::new(false);
            self.batch(
                self.opts.lanes(),
                true,
                |lane| {
                    dispatched.set(true);
                    StripJob {
                        n_sets: k as u32,
                        warm_start: Some(source.placements.clone()),
                        target_length: Some(lo + width - need),
                        explore_secs: secs,
                        compress_secs: 0.,
                        workers: self.opts.lane_workers,
                        seed: lane as u64 + 1 + 1000 * round,
                        cancel: cancel.clone(),
                        ..Default::default()
                    }
                },
                |_, strip| {
                    if winner.is_none() {
                        let region = Solution {
                            placements: strip.placements,
                        };
                        let (lo, hi) = extent(&self.inst, &region);
                        if hi - lo <= width - need + 1e-9 {
                            winner = Some(region);
                            cancel.store(true, Ordering::Release);
                        }
                    }
                    Ok(())
                },
            )?;
            if !dispatched.get() {
                return skip("stopped");
            }
            round += 1;
            let qualified = winner.is_some();
            let accepted = winner.is_some_and(|region| {
                if self.stopped() {
                    return false;
                }
                let mut next = work.boxed_copy();
                let index = next.weights.len();
                next.add(&self.inst, k, region);
                for i in &mut plan {
                    if *i == t {
                        *i = index;
                    }
                }
                if !retile(&next, &plan) {
                    return false;
                }
                work = next;
                true
            });
            if debug {
                eprintln!(
                    "hpfn-debug: shrink target={target} k={k} m={m} width={width} need={need} qualified={qualified} accepted={accepted}{}",
                    debug_suffix()
                );
            }
            if !accepted {
                return Ok(());
            }
            self.opts.publish("shrink", target);
        }
    }

    fn race(&self, best: &BestStore, shelf: Solution) -> Result<u64, String> {
        let limit = self.inst.n_max().min(PLAN_CAP);
        let shelf = Arc::new(shelf);
        let mut attempts = 0;
        let mut jump = 0;
        let mut retry_cold = false;
        while !self.stopped() {
            let (n, incumbent) = {
                let best = best.0.lock().unwrap();
                (best.n, best.solution.clone())
            };
            if n >= limit {
                break;
            }
            let target = jump.max(n + 1);
            jump = 0;
            let warm = if retry_cold {
                retry_cold = false;
                None
            } else {
                let inst = self.inst.clone();
                let cells = self.cells.clone();
                let mode = self.opts.warm;
                let shelf = shelf.clone();
                let Some(warm) = before(self.stop, &self.live_lanes, move || {
                    let stack = || warm_start(&inst, &incumbent, &shelf, n, target);
                    let squeezed = || {
                        let placements = stack()?;
                        squeeze(&inst, Solution { placements })
                    };
                    match mode {
                        Warm::Stack => stack(),
                        Warm::Squeeze => squeezed(),
                        Warm::Tiling => cells
                            .warm_tiling(&inst, target)
                            .and_then(|sol| squeeze(&inst, sol))
                            .or_else(squeezed),
                    }
                }) else {
                    break;
                };
                warm
            };
            let cancel = Arc::new(AtomicBool::new(false));
            *self.attempt.lock().unwrap() = cancel.clone();
            if self.stopped() {
                break;
            }
            let mut secs = self
                .stop
                .saturating_duration_since(Instant::now())
                .as_secs_f64();
            if let Some(cap) = self.opts.race_secs {
                secs = secs.min(cap);
            }
            if target > n + 1 {
                secs = secs.min(self.opts.jump_secs);
            }
            let mut returned = false;
            let mut won = false;
            let rejected = self.batch(
                self.opts.lanes(),
                false,
                |lane| StripJob {
                    n_sets: target as u32,
                    workers: self.opts.lane_workers,
                    seed: lane as u64 + 1000 * attempts,
                    explore_secs: secs,
                    compress_secs: 0.,
                    cancel: cancel.clone(),
                    target_length: Some(self.inst.l),
                    warm_start: warm.clone(),
                    ..Default::default()
                },
                |_, strip| {
                    returned = true;
                    if !won && strip.length <= self.inst.l {
                        let inst = self.inst.clone();
                        let check = move || {
                            checked(
                                &inst,
                                Solution {
                                    placements: strip.placements,
                                },
                            )
                        };
                        let Some(candidate) = before(self.drain_until, &self.live_lanes, check)
                        else {
                            return Ok(());
                        };
                        let candidate = candidate?;
                        let count = candidate.0;
                        if best.offer("race", candidate) {
                            self.opts.publish("race", count);
                            won = true;
                            cancel.store(true, Ordering::Release);
                            let predicted =
                                (count as f64 * self.inst.l / strip.length).floor() as usize;
                            if predicted > count + 1 && self.opts.jump_secs > 0. {
                                jump = predicted.min(limit);
                            }
                        }
                    }
                    Ok(())
                },
            )?;
            attempts += 1;
            // Drain all siblings first. A winner supersedes any rejection.
            if rejected && warm.is_some() && !won {
                jump = target;
                retry_cold = true;
                continue;
            }
            if target == n + 1 && (!returned || (self.opts.race_secs.is_some() && !won)) {
                break;
            }
        }
        Ok(attempts)
    }
}

pub fn solve(inst: &Instance, opts: &Options) -> Result<Outcome, String> {
    solve_from(inst, opts, Instant::now())
}

/// Include CLI parsing and input I/O in the deadline when given process start.
pub fn solve_from(inst: &Instance, opts: &Options, start: Instant) -> Result<Outcome, String> {
    run(inst, opts, start, solve_strip)
}

fn cutoffs(start: Instant, budget: Duration) -> Result<(Instant, Instant), String> {
    let until = |offset| start.checked_add(offset).ok_or("deadline out of range");
    if budget.is_zero() {
        // Legacy shelf-only mode stops search immediately.
        return Ok((start, until(Duration::from_millis(100))?));
    }
    // Keep the full reserves on long runs without starving short ones.
    let stop = until(budget - Duration::from_millis(1500).min(budget / 2))?;
    let drain_until = until(budget - Duration::from_millis(300).min(budget / 4))?;
    Ok((stop, drain_until))
}

fn run(inst: &Instance, opts: &Options, start: Instant, engine: Engine) -> Result<Outcome, String> {
    if !(1..=8).contains(&opts.max_k) {
        return Err("max-k must be in 1..=8".into());
    }
    if opts.double > 4 {
        return Err("double must be in 0..=4".into());
    }
    if opts.threads == 0 || opts.lane_workers == 0 {
        return Err("threads and lane workers must be positive".into());
    }
    let duration = |s| Duration::try_from_secs_f64(s).map_err(|e| format!("invalid time: {e}"));
    let budget = duration(opts.deadline)?;
    duration(opts.cell_secs)?;
    duration(opts.double_secs)?;
    duration(opts.shrink_secs)?;
    duration(opts.jump_secs)?;
    if let Some(secs) = opts.race_secs {
        duration(secs)?;
    }
    let (stop, drain_until) = cutoffs(start, budget)?;
    let cancel = Arc::new(AtomicBool::new(false));
    let attempt = Arc::new(Mutex::new(cancel.clone()));
    let mut search = Search {
        inst: Arc::new(inst.clone()),
        opts,
        cells: Arc::new(Cells::default()),
        engine,
        live_lanes: LiveLanes::default(),
        stop,
        cancel: cancel.clone(),
        attempt: attempt.clone(),
        drain_until,
    };
    let (done, wait) = mpsc::channel::<()>();
    let watchdog = thread::spawn(move || {
        let _ = wait.recv_timeout(stop.saturating_duration_since(Instant::now()));
        cancel.store(true, Ordering::Release);
        attempt.lock().unwrap().store(true, Ordering::Release);
    });

    opts.publish("shelf", 0);
    let shelf_inst = search.inst.clone();
    let (shelf_n, shelf) = before(drain_until, &search.live_lanes, move || {
        let sol = shelf::solve_until(&shelf_inst, Some(drain_until));
        (Instant::now() < drain_until).then(|| checked(&shelf_inst, sol))
    })
    .flatten()
    .unwrap_or_else(|| checked(inst, Solution::default()))?;
    let best = BestStore::new(start, shelf_n, shelf.clone());
    let mut b_n = 0;
    if opts.strategy != Strategy::A && !search.stopped() {
        opts.publish("cells", shelf_n);
        if let Some(b) = search.cells()? {
            b_n = b.0;
            best.offer("cells", b);
        }
        best.mark("cells_end");
    }
    if opts.shrink && opts.strategy != Strategy::A {
        search.shrink(&search.cells, &best)?;
        best.mark("shrink_end");
    }
    let attempts = if opts.strategy != Strategy::B && opts.race_secs != Some(0.) {
        #[cfg(test)]
        if opts.strategy == Strategy::Ab && opts.double > 0 && !search.stopped() {
            // `before()` workers are counted too and may still be exiting after
            // sending their result; engine lanes would stay alive for seconds.
            let waited = Instant::now();
            while search.live_lanes.count() > 0 && waited.elapsed() < Duration::from_millis(200) {
                thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(search.live_lanes.count(), 0, "cell lane alive before race");
        }
        let current = best.0.lock().unwrap().n;
        opts.publish("race", current);
        let attempts = search.race(&best, shelf)?;
        best.mark("race_end");
        attempts
    } else {
        0
    };
    drop(done);
    watchdog.join().map_err(|_| "watchdog panicked")?;
    let Best {
        n: final_n,
        solution,
        trace,
        ..
    } = best.0.into_inner().unwrap();
    // Counts only increase, so the first match always precedes any end marker.
    let best_ms = trace.iter().find(|event| event.n == final_n).unwrap().ms;
    opts.publish("validate", final_n);
    Ok(Outcome {
        solution,
        shelf_n,
        b_n,
        final_n,
        attempts,
        best_ms,
        trace,
        live_lanes: search.live_lanes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::{parse_instance, read_instance};
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn contest_options_override_only_the_bench_settings() {
        let contest = Options::contest();
        let defaults = Options::default();

        assert_eq!(contest.deadline, 110.0);
        assert_eq!(contest.double, 2);
        assert_eq!(contest.race_secs, Some(0.0));
        assert_eq!(contest.cell_secs, 35.0);

        assert_eq!(contest.progress.is_some(), defaults.progress.is_some());
        assert_eq!(contest.threads, defaults.threads);
        assert_eq!(contest.lane_workers, defaults.lane_workers);
        assert_eq!(contest.max_k, defaults.max_k);
        assert_eq!(contest.double_secs, defaults.double_secs);
        assert_eq!(contest.shrink, defaults.shrink);
        assert_eq!(contest.shrink_plan, defaults.shrink_plan);
        assert_eq!(contest.shrink_secs, defaults.shrink_secs);
        assert_eq!(contest.pitch, defaults.pitch);
        assert_eq!(contest.warm, defaults.warm);
        assert_eq!(contest.jump_secs, defaults.jump_secs);
        assert_eq!(contest.strategy, defaults.strategy);
    }

    fn training() -> Instance {
        read_instance("data/train/set_000000.json").unwrap()
    }

    fn check_short_deadline(deadline: f64) {
        let inst = training();
        let opts = Options {
            deadline,
            ..Default::default()
        };
        let start = Instant::now();
        let out = solve(&inst, &opts).unwrap();
        let elapsed = start.elapsed();
        let report = validate(&inst, &emit(&inst, &out.solution), Mode::Strict).unwrap();
        eprintln!(
            "deadline={deadline} elapsed={elapsed:?} shelf={} final={} Ne={}",
            out.shelf_n, out.final_n, report.ne
        );
        assert!(elapsed <= Duration::from_secs_f64(deadline) + Duration::from_millis(250));
        assert!(out.shelf_n >= 1 && out.final_n >= out.shelf_n);
        assert_eq!((report.ne, report.n_valid), (0, out.final_n));
    }

    #[test]
    fn short_deadline_zero() {
        check_short_deadline(0.);
    }

    #[test]
    fn short_deadline_100ms() {
        check_short_deadline(0.1);
    }

    #[test]
    fn short_deadline_300ms() {
        check_short_deadline(0.3);
    }

    #[test]
    fn short_deadline_500ms() {
        check_short_deadline(0.5);
    }

    #[test]
    fn search_and_drain_cutoffs_scale_independently() {
        let start = Instant::now();
        let ms = Duration::from_millis;
        for (budget, stop, drain) in [
            (0, 0, 100),
            (100, 50, 75),
            (400, 200, 300),
            (2000, 1000, 1700),
            (100_000, 98_500, 99_700),
        ] {
            assert_eq!(
                cutoffs(start, ms(budget)).unwrap(),
                (start + ms(stop), start + ms(drain)),
                "budget={budget}ms"
            );
        }
    }

    #[test]
    fn before_counts_late_workers_until_return_or_panic() {
        let live = LiveLanes::default();
        for panic in [false, true] {
            let (release, wait) = mpsc::channel();
            let cutoff = Instant::now() + Duration::from_millis(100);
            let result = before(cutoff, &live, move || {
                wait.recv().unwrap();
                assert!(!panic, "simulated late worker panic");
            });
            assert!(result.is_none());
            assert_eq!(live.count(), 1);
            release.send(()).unwrap();
            let returned = Instant::now();
            while live.count() != 0 {
                assert!(returned.elapsed() < Duration::from_secs(2));
                thread::sleep(Duration::from_millis(5));
            }
        }
    }

    // Four horizontal rectangles fit on the shelf. Rotating gives seven,
    // and a five-set success predicts floor(5 * 44 / 29.04) = 7.
    fn rectangles() -> Instance {
        parse_instance(
            r#"{"L":44,"W":11,"pieces":[
            {"id":"p","quantity":1,"vertices":[[0,0],[10,0],[10,5],[0,5]]}
        ]}"#,
        )
        .unwrap()
    }

    fn rotated(n: u32) -> StripResult {
        let placements = (1..=n)
            .map(|set_id| Placement {
                type_idx: 0,
                set_id,
                theta: std::f64::consts::FRAC_PI_2,
                tx: 5. + f64::from(set_id - 1) * 6.01,
                ty: 0.,
            })
            .collect();
        StripResult {
            length: 5. + f64::from(n - 1) * 6.01,
            placements,
            density: 0.,
            elapsed_secs: 0.,
        }
    }

    #[test]
    fn trace_uses_run_start_and_first_time_at_final_count() {
        let opts = Options {
            max_k: 1,
            threads: 1,
            ..Default::default()
        };
        let start = Instant::now() - Duration::from_millis(100);
        let out = run(&rectangles(), &opts, start, |_, job| {
            if job.n_sets == 1 {
                return Ok(rotated(1));
            }
            thread::sleep(Duration::from_millis(20));
            Err("no improvement".into())
        })
        .unwrap();
        let events: Vec<_> = out.trace.iter().map(|e| (e.phase, e.n)).collect();
        assert_eq!(
            events,
            [
                ("shelf", 4),
                ("cells", 7),
                ("cells_end", 7),
                ("race_end", 7)
            ]
        );
        assert!(out.trace[0].ms >= 100);
        assert!(out.trace.windows(2).all(|w| w[0].ms <= w[1].ms));
        assert_eq!(out.best_ms, out.trace[1].ms);
        assert!(out.best_ms < out.trace[3].ms);
        assert!(u128::from(out.best_ms) <= start.elapsed().as_millis());
    }

    #[test]
    fn concurrent_offers_trace_only_accepted_counts_in_order() {
        let best = BestStore::new(Instant::now(), 4, Solution::default());
        let accepted = AtomicUsize::new(0);
        thread::scope(|scope| {
            for n in [5, 6, 5, 4, 7, 6, 7] {
                let best = &best;
                let accepted = &accepted;
                scope.spawn(move || {
                    if best.offer("race", (n, Solution::default())) {
                        accepted.fetch_add(1, Ordering::Relaxed);
                    }
                });
            }
        });
        let best = best.0.into_inner().unwrap();
        assert_eq!(best.trace.len(), 1 + accepted.into_inner());
        assert_eq!(best.trace.last().unwrap().n, 7);
        assert!(
            best.trace
                .windows(2)
                .all(|w| w[0].n < w[1].n && w[0].ms <= w[1].ms)
        );
    }

    #[test]
    fn trace_format_is_csv_safe() {
        let trace = [
            TraceEvent {
                ms: 800,
                phase: "shelf",
                n: 25,
            },
            TraceEvent {
                ms: 41000,
                phase: "cells",
                n: 31,
            },
        ];
        assert_eq!(format_trace(&trace), "shelf:25@800;cells:31@41000");
    }

    fn capped_race(secs: f64) -> Options {
        Options {
            strategy: Strategy::A,
            threads: 1,
            deadline: 5.,
            race_secs: Some(secs),
            jump_secs: 0.,
            ..Default::default()
        }
    }

    #[test]
    fn zero_race_secs_skips_the_race() {
        let start = Instant::now();
        let out = run(&rectangles(), &capped_race(0.), start, |_, _| {
            Err("miss".into())
        })
        .unwrap();
        assert!(start.elapsed() < Duration::from_secs(1));
        assert_eq!((out.attempts, out.final_n), (0, out.shelf_n));
        assert_eq!(out.trace.len(), 1);
        assert_eq!(out.trace[0].phase, "shelf");
        assert_eq!(out.best_ms, out.trace[0].ms);
    }

    #[test]
    fn capped_race_stops_on_a_returned_miss_but_continues_after_a_win() {
        static JOBS: Mutex<Vec<(u32, f64)>> = Mutex::new(Vec::new());
        fn fake<const WIN: bool>(_: &Instance, job: &StripJob) -> Result<StripResult, String> {
            JOBS.lock().unwrap().push((job.n_sets, job.explore_secs));
            if WIN && job.n_sets == 5 {
                return Ok(rotated(5));
            }
            thread::sleep(Duration::from_secs_f64(job.explore_secs));
            Ok(rotated(8)) // too long, but the lane returned successfully
        }
        for win in [false, true] {
            let engine: Engine = if win { fake::<true> } else { fake::<false> };
            let start = Instant::now();
            let out = run(&rectangles(), &capped_race(0.5), start, engine).unwrap();
            assert!(start.elapsed() < Duration::from_secs_f64(2.5));
            let jobs = std::mem::take(&mut *JOBS.lock().unwrap());
            assert_eq!(out.attempts, 1 + u64::from(win));
            assert_eq!(out.final_n, out.shelf_n + usize::from(win));
            assert_eq!(jobs, &[(5, 0.5), (6, 0.5)][..out.attempts as usize]);
            assert_eq!(out.trace.last().unwrap().phase, "race_end");
            assert_eq!(out.best_ms, out.trace[usize::from(win)].ms);
            if win {
                assert_eq!(out.trace[1].phase, "race");
            }
        }
    }

    #[test]
    fn remaining_time_limits_both_modes_but_only_capped_race_stops_on_a_miss() {
        static JOBS: Mutex<Vec<f64>> = Mutex::new(Vec::new());
        for (race_secs, attempts) in [(None, 2), (Some(10.), 1)] {
            let opts = Options {
                strategy: Strategy::A,
                threads: 1,
                deadline: 5.,
                race_secs,
                ..Default::default()
            };
            let start = Instant::now();
            let (stop, _) = cutoffs(start, Duration::from_secs_f64(opts.deadline)).unwrap();
            let out = run(&rectangles(), &opts, start, |_, job| {
                JOBS.lock().unwrap().push(job.explore_secs);
                if job.seed == 0 {
                    Ok(rotated(8))
                } else {
                    Err("done".into())
                }
            })
            .unwrap();
            let jobs = std::mem::take(&mut *JOBS.lock().unwrap());
            assert_eq!(out.attempts, attempts);
            assert_eq!(jobs.len(), attempts as usize);
            for secs in jobs {
                assert!(secs <= (stop - start).as_secs_f64());
                assert!(secs >= stop.saturating_duration_since(Instant::now()).as_secs_f64());
            }
        }
    }

    #[test]
    fn capped_race_retries_rejected_warm_start_and_falls_back_after_jump() {
        static JOBS: Mutex<Vec<(u32, bool, f64)>> = Mutex::new(Vec::new());
        for jump_secs in [0.25, 1.] {
            let opts = Options {
                jump_secs,
                ..capped_race(0.5)
            };
            let out = run(&rectangles(), &opts, Instant::now(), |_, job| {
                let warm = job.warm_start.is_some();
                JOBS.lock()
                    .unwrap()
                    .push((job.n_sets, warm, job.explore_secs));
                match (job.n_sets, warm) {
                    (5, true) => Err("warm start: rejected".into()),
                    (5, false) => Ok(rotated(5)),
                    _ => Err("miss".into()),
                }
            })
            .unwrap();
            assert_eq!((out.attempts, out.final_n), (4, 5));
            assert_eq!(
                std::mem::take(&mut *JOBS.lock().unwrap()),
                [
                    (5, true, 0.5),
                    (5, false, 0.5),
                    (7, true, jump_secs.min(0.5)),
                    (6, true, 0.5)
                ]
            );
        }
    }

    #[test]
    fn invalid_race_secs_are_errors() {
        for secs in [-1., f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let err = run(&rectangles(), &capped_race(secs), Instant::now(), |_, _| {
                Err("miss".into())
            })
            .unwrap_err();
            assert!(err.starts_with("invalid time:"));
        }
    }

    #[test]
    fn failed_jump_retries_one_more_from_the_last_winner() {
        static JOBS: Mutex<Vec<(u32, u64)>> = Mutex::new(Vec::new());
        let opts = Options {
            strategy: Strategy::A,
            threads: 1,
            jump_secs: 0.25,
            ..Default::default()
        };
        let r = run(&rectangles(), &opts, Instant::now(), |_, job| {
            JOBS.lock().unwrap().push((job.n_sets, job.seed));
            if job.n_sets == 7 && job.explore_secs == 0.25 {
                return Ok(rotated(8)); // wider than the sheet
            }
            if job.n_sets >= 7 {
                return Err("no further improvement".into());
            }
            Ok(rotated(job.n_sets))
        })
        .unwrap();
        assert_eq!(
            *JOBS.lock().unwrap(),
            [(5, 0), (7, 1000), (6, 2000), (7, 3000)]
        );
        assert_eq!((r.final_n, r.attempts), (6, 4));
    }

    #[test]
    fn progress_only_publishes_checked_winners() {
        static SNAPSHOT: Mutex<Option<Arc<Mutex<Progress>>>> = Mutex::new(None);
        let progress = Arc::new(Mutex::new(Progress::default()));
        *SNAPSHOT.lock().unwrap() = Some(progress.clone());
        let opts = Options {
            threads: 1,
            progress: Some(progress.clone()),
            ..Default::default()
        };
        let result = run(&rectangles(), &opts, Instant::now(), |_, job| {
            let state = SNAPSHOT.lock().unwrap();
            let snapshot = state.as_ref().unwrap().lock().unwrap();
            if job.n_sets <= 4 {
                assert_eq!((snapshot.phase, snapshot.best_n), ("cells", 4));
                Ok(rotated(job.n_sets))
            } else {
                assert_eq!((snapshot.phase, snapshot.best_n), ("race", 7));
                Err("finished".into())
            }
        })
        .unwrap();
        assert_eq!((result.final_n, result.attempts), (7, 1));
        assert_eq!(progress.lock().unwrap().best_n, 7);
    }

    #[test]
    fn cells_queue_and_only_ab_races_the_best_tiling() {
        static JOBS: Mutex<Vec<u32>> = Mutex::new(Vec::new());
        for strategy in [Strategy::B, Strategy::Ab] {
            let opts = Options {
                strategy,
                threads: 1,
                ..Default::default()
            };
            let r = run(&rectangles(), &opts, Instant::now(), |_, job| {
                JOBS.lock().unwrap().push(job.n_sets);
                match job.n_sets {
                    1 => Ok(rotated(1)),
                    2 => panic!("simulated lane panic"),
                    _ => Err("no candidate".into()),
                }
            })
            .unwrap();
            assert_eq!((r.shelf_n, r.b_n, r.final_n), (4, 7, 7));
            let mut expected = vec![1, 2, 3, 4];
            if strategy == Strategy::Ab {
                expected.push(8);
            }
            assert_eq!(std::mem::take(&mut *JOBS.lock().unwrap()), expected);
        }
    }

    #[test]
    fn repaired_tiling_cannot_displace_better_shelf() {
        let opts = Options {
            strategy: Strategy::B,
            ..Default::default()
        };
        let r = run(&rectangles(), &opts, Instant::now(), |_, job| {
            let mut bad = rotated(job.n_sets);
            for p in &mut bad.placements {
                p.ty = -2.;
            }
            Ok(bad)
        })
        .unwrap();
        assert_eq!((r.shelf_n, r.b_n, r.final_n), (4, 0, 4));
    }

    #[test]
    fn winning_lane_cancels_siblings_but_not_next_attempt() {
        static CANCELLED: AtomicUsize = AtomicUsize::new(0);
        static FRESH: AtomicUsize = AtomicUsize::new(0);
        let opts = Options {
            strategy: Strategy::A,
            deadline: 5.,
            jump_secs: 0.,
            ..Default::default()
        };
        let r = run(&rectangles(), &opts, Instant::now(), |_, job| {
            if job.n_sets == 6 {
                if !job.cancel.load(Ordering::Acquire) && CANCELLED.load(Ordering::Acquire) == 2 {
                    FRESH.fetch_add(1, Ordering::Release);
                }
                return Err("end race".into());
            }
            if job.seed == 1 {
                return Ok(rotated(5));
            }
            let start = Instant::now();
            while !job.cancel.load(Ordering::Acquire) {
                if start.elapsed() > Duration::from_secs(1) {
                    return Err("sibling was not cancelled".into());
                }
                thread::sleep(Duration::from_millis(1));
            }
            CANCELLED.fetch_add(1, Ordering::Release);
            Err("cancelled".into())
        })
        .unwrap();
        assert_eq!((r.final_n, r.attempts), (5, 2));
        assert_eq!(FRESH.load(Ordering::Acquire), 3);
    }

    #[test]
    fn rejected_warm_start_preserves_the_shelf_when_retry_fails() {
        let opts = Options {
            strategy: Strategy::A,
            threads: 1,
            deadline: 2.,
            ..Default::default()
        };
        let result = run(&rectangles(), &opts, Instant::now(), |_, _| {
            Err("warm start: simulated import failure".into())
        })
        .unwrap();
        assert_eq!((result.shelf_n, result.final_n), (4, 4));
    }

    #[test]
    fn rejected_warm_start_retries_once_cold_and_keeps_the_winner() {
        static JOBS: Mutex<Vec<(u32, bool)>> = Mutex::new(Vec::new());
        let opts = Options {
            strategy: Strategy::A,
            threads: 1,
            deadline: 2.,
            jump_secs: 0.,
            ..Default::default()
        };
        let result = run(&rectangles(), &opts, Instant::now(), |_, job| {
            let warm = job.warm_start.is_some();
            JOBS.lock().unwrap().push((job.n_sets, warm));
            if job.n_sets == 5 && !warm {
                Ok(rotated(5))
            } else {
                Err("warm start: rejected".into())
            }
        })
        .unwrap();
        assert_eq!(
            *JOBS.lock().unwrap(),
            [(5, true), (5, false), (6, true), (6, false)]
        );
        assert_eq!(result.final_n, 5);
    }

    #[test]
    fn rejected_warm_start_does_not_retry_a_winning_batch() {
        static COLD: AtomicUsize = AtomicUsize::new(0);
        let opts = Options {
            strategy: Strategy::A,
            deadline: 2.,
            threads: 3,
            lane_workers: 1,
            jump_secs: 0.,
            ..Default::default()
        };
        let result = run(&rectangles(), &opts, Instant::now(), |_, job| {
            if job.warm_start.is_none() {
                COLD.fetch_add(1, Ordering::Relaxed);
            }
            match (job.n_sets, job.seed) {
                (5, 0) => Err("warm start: rejected".into()),
                (5, 1) => Ok(rotated(5)),
                _ => Err("end race".into()),
            }
        })
        .unwrap();
        assert_eq!(COLD.load(Ordering::Relaxed), 0);
        assert_eq!((result.final_n, result.attempts), (5, 2));
    }

    #[test]
    fn rejected_warm_start_after_stop_cannot_launch_a_retry() {
        let opts = Options {
            strategy: Strategy::A,
            threads: 1,
            deadline: 2.,
            ..Default::default()
        };
        let result = run(&rectangles(), &opts, Instant::now(), |_, job| {
            while !job.cancel.load(Ordering::Acquire) {
                thread::sleep(Duration::from_millis(1));
            }
            Err("warm start: rejected".into())
        })
        .unwrap();
        assert_eq!((result.attempts, result.final_n), (1, 4));
    }

    #[test]
    fn failed_cold_retry_preserves_better_cells() {
        let opts = Options {
            strategy: Strategy::Ab,
            max_k: 1,
            deadline: 2.,
            threads: 1,
            ..Default::default()
        };
        let result = run(&rectangles(), &opts, Instant::now(), |_, job| {
            if job.target_length.is_none() {
                Ok(rotated(1))
            } else if job.warm_start.is_some() {
                Err("warm start: rejected".into())
            } else {
                Err("no candidate".into())
            }
        })
        .unwrap();
        assert_eq!((result.shelf_n, result.b_n, result.final_n), (4, 7, 7));
        assert_eq!(result.attempts, 2);
    }

    #[test]
    fn boxed_rectangle_does_not_pay_for_the_strip_margin() {
        let inst = parse_instance(
            r#"{"L":6000,"W":1500,"pieces":[
                {"id":"p","quantity":1,"vertices":[[0,0],[2999,0],[2999,1400],[0,1400]]}
            ]}"#,
        )
        .unwrap();
        let opts = Options {
            strategy: Strategy::B,
            max_k: 1,
            pitch: false,
            deadline: 2.,
            threads: 1,
            lane_workers: 1,
            cell_secs: 0.,
            ..Default::default()
        };
        assert_eq!(solve(&inst, &opts).unwrap().b_n, 2);
    }

    #[test]
    fn pitch_deadline_keeps_the_checked_boxed_polygon() {
        let mut inst = rectangles();
        inst.l = 6000.;
        inst.w = 1500.;
        inst.types[0].verts = (0..96)
            .map(|i| {
                let (s, c) = (f64::from(i) * std::f64::consts::PI / 48.).sin_cos();
                [700. + (690. * c).round(), 700. + (690. * s).round()]
            })
            .collect();
        let opts = Options {
            strategy: Strategy::B,
            max_k: 8,
            deadline: 2.,
            threads: 3,
            lane_workers: 1,
            cell_secs: 0.,
            ..Default::default()
        };
        let start = Instant::now();
        let out = solve(&inst, &opts).unwrap();
        assert!(
            start.elapsed() < Duration::from_millis(2500),
            "{:?}",
            start.elapsed()
        );
        assert_eq!(out.b_n, 4);
        let report = validate(&inst, &emit(&inst, &out.solution), Mode::Strict).unwrap();
        assert_eq!((report.ne, report.n_valid), (0, 4));
    }

    #[test]
    fn real_cells_compare_checked_tilings_from_the_same_runs() {
        static STRIPS: Mutex<Vec<(usize, Solution)>> = Mutex::new(Vec::new());
        let inst = training();
        let opts = Options {
            strategy: Strategy::B,
            threads: 4,
            deadline: 10.,
            cell_secs: 2.,
            ..Default::default()
        };
        assert!(opts.pitch);
        let out = run(&inst, &opts, Instant::now(), |inst, job| {
            let strip = solve_strip(inst, job)?;
            STRIPS.lock().unwrap().push((
                job.n_sets as usize,
                Solution {
                    placements: strip.placements.clone(),
                },
            ));
            Ok(strip)
        })
        .unwrap();
        let mut cells = Cells::default();
        for (k, sol) in STRIPS.lock().unwrap().drain(..) {
            cells.add(&inst, k, sol);
        }
        assert!(!cells.solutions.is_empty());
        let cutoff = Instant::now() + Duration::from_secs(10);
        let boxed = checked(&inst, cells.boxed(&inst, cutoff).unwrap()).unwrap();
        cells.prepare_pitch(&inst, cutoff).unwrap();
        let pitched = checked(&inst, cells.pitched(&inst, cutoff).unwrap()).unwrap();
        eprintln!(
            "boxed={}, pitched={}, selected={}",
            boxed.0, pitched.0, out.b_n
        );
        assert!(pitched.0 >= boxed.0 && pitched.0 > 0);
        assert_eq!(out.b_n, pitched.0);
        if out.b_n > out.shelf_n {
            assert_eq!(emit(&inst, &out.solution), emit(&inst, &pitched.1));
        }
        let report = validate(&inst, &emit(&inst, &out.solution), Mode::Strict).unwrap();
        assert_eq!((report.ne, report.n_valid), (0, out.final_n));
    }

    #[test]
    fn pitch_switch_controls_both_the_cells_and_the_exact_warm_start() {
        let inst = parse_instance(
            r#"{"L":22,"W":20,"pieces":[
                {"id":"t","quantity":1,"vertices":[[0,0],[20,0],[0,20]]}
            ]}"#,
        )
        .unwrap();
        let triangle = Solution {
            placements: vec![Placement {
                type_idx: 0,
                set_id: 1,
                theta: 0.,
                tx: 0.,
                ty: 0.,
            }],
        };
        for (pitch, expected) in [(false, 1), (true, 2)] {
            let mut cells = Cells::default();
            cells.weights.push((20., 1));
            cells.solutions.push(triangle.clone());
            let end = Instant::now() + Duration::from_secs(2);
            let winner = cells
                .best_tiling(&Arc::new(inst.clone()), pitch, end, &LiveLanes::default())
                .unwrap()
                .unwrap();
            assert_eq!(winner.0, expected);
            let warm = cells.warm_tiling(&inst, 2).unwrap();
            assert_eq!(warm.placements.len(), 2);
            assert_eq!(extent(&inst, &warm).1 <= inst.l, pitch);
            assert_eq!(!cells.pitches.is_empty(), pitch);
        }
    }

    #[test]
    fn pitched_layout_wins_a_valid_count_tie() {
        let mut inst = rectangles();
        inst.l = 12.;
        let mut cells = Cells::default();
        cells.weights.push((5., 1));
        cells.solutions.push(Solution {
            placements: rotated(1).placements,
        });
        let end = Instant::now() + Duration::from_secs(2);
        let boxed = checked(&inst, cells.boxed(&inst, end).unwrap()).unwrap();
        let winner = cells
            .best_tiling(&Arc::new(inst.clone()), true, end, &LiveLanes::default())
            .unwrap()
            .unwrap();
        assert_eq!((boxed.0, winner.0), (2, 2));
        // Only the original tiler adds the extra rounding allowance.
        assert!(extent(&inst, &winner.1).1 < extent(&inst, &boxed.1).1);
    }

    #[test]
    fn invalid_pitched_sets_cannot_displace_a_checked_boxed_tiling() {
        let mut cells = Cells::default();
        // The second strip has a short actual x extent but violates the y border.
        let mut bad = rotated(2).placements;
        for p in &mut bad {
            p.ty = -2.;
            p.tx -= f64::from(p.set_id - 1);
        }
        cells.weights = vec![(5., 1), (44., 2)];
        cells.solutions = vec![
            Solution {
                placements: rotated(1).placements,
            },
            Solution { placements: bad },
        ];
        let inst = rectangles();
        let end = Instant::now() + Duration::from_secs(2);
        let winner = cells
            .best_tiling(&Arc::new(inst.clone()), true, end, &LiveLanes::default())
            .unwrap()
            .unwrap();
        assert_eq!(winner.0, 7);
        assert!(
            checked(&inst, cells.pitched(&inst, end).unwrap())
                .unwrap()
                .0
                < winner.0
        );
    }

    #[test]
    fn expired_cutoff_discards_even_a_feasible_shelf() {
        let inst = rectangles();
        let opts = Options {
            deadline: 1.,
            ..Default::default()
        };
        let start = Instant::now() - Duration::from_secs(2);
        let out = solve_from(&inst, &opts, start).unwrap();
        assert_eq!((out.shelf_n, out.final_n, out.attempts), (0, 0, 0));
        assert!(out.solution.placements.is_empty());
        assert_eq!(checked(&inst, out.solution).unwrap().0, 0);
    }

    #[test]
    fn plans_cap_counts_without_truncating_exact_requests() {
        let cells = [(1., 1)];
        let variants = [(1, 1.)];
        let pitches = [vec![1. + boxed_gap()]];
        for limit in [2, PLAN_CAP, PLAN_CAP + 1, usize::MAX] {
            let expected = limit.min(PLAN_CAP);
            assert_eq!(knapsack(&cells, f64::INFINITY, limit).len(), expected);
            assert_eq!(
                pitch::plan(&variants, &pitches, f64::INFINITY, limit).len(),
                expected
            );
            let exact = (limit == expected).then_some(expected);
            assert_eq!(exact_plan(&cells, limit).map(|v| v.len()), exact);
            assert_eq!(
                pitch::exact_plan(&variants, &pitches, limit).map(|v| v.len()),
                exact
            );
        }
        assert!(plan_table(1, usize::MAX, 0usize).is_none());
        assert!(plan_table(0, usize::MAX, 0usize).is_none());
    }

    #[test]
    fn tiny_circle_keeps_its_area_bound_and_has_a_valid_timed_answer() {
        let inst = parse_instance(
            r#"{"L":100,"W":100,"pieces":[{"id":"c","quantity":1,"radius":0.001}]}"#,
        )
        .unwrap();
        assert_eq!(inst.n_max(), 3_183_098_861);
        // A diameter of 0.002 plus the boxed gap fits 99 times, not 100.
        assert_eq!(
            knapsack(&[(0.002, 1)], inst.l + boxed_gap(), inst.n_max()).len(),
            99
        );
        let opts = Options {
            deadline: 0.5,
            threads: 1,
            ..Default::default()
        };
        let out = solve(&inst, &opts).unwrap();
        let report = validate(&inst, &emit(&inst, &out.solution), Mode::Strict).unwrap();
        assert_eq!((report.ne, report.n_valid), (0, out.final_n));
    }

    #[test]
    fn race_jump_is_capped_then_retries_the_next_count() {
        static JOBS: Mutex<Vec<u32>> = Mutex::new(Vec::new());
        // Too short for a shelf with padding. The first strip predicts 50,000 sets.
        let inst = parse_instance(
            r#"{"L":100,"W":0.5,"pieces":[{"id":"c","quantity":1,"radius":0.001}]}"#,
        )
        .unwrap();
        let opts = Options {
            strategy: Strategy::A,
            threads: 1,
            deadline: 3.,
            ..Default::default()
        };
        let out = run(&inst, &opts, Instant::now(), |_, job| {
            JOBS.lock().unwrap().push(job.n_sets);
            if job.n_sets != 1 {
                return Err("no larger layout".into());
            }
            let mut strip = rotated(1);
            strip.placements[0].tx = 0.001;
            strip.placements[0].ty = 0.001;
            strip.length = 0.002;
            Ok(strip)
        })
        .unwrap();
        assert_eq!(*JOBS.lock().unwrap(), [1, PLAN_CAP as u32, 2]);
        assert_eq!(out.final_n, 1);
    }

    #[test]
    fn double_options_and_limits() {
        let mut opts = Options {
            deadline: 0.,
            ..Default::default()
        };
        assert_eq!((opts.double, opts.double_secs), (0, 10.));
        for levels in [0, 4] {
            opts.double = levels;
            solve(&rectangles(), &opts).unwrap();
        }
        opts.double = 5;
        assert_eq!(
            solve(&rectangles(), &opts).unwrap_err(),
            "double must be in 0..=4"
        );
        opts.double = 0;
        for secs in [f64::NAN, -1., f64::INFINITY] {
            opts.double_secs = secs;
            assert!(
                solve(&rectangles(), &opts)
                    .unwrap_err()
                    .starts_with("invalid time:")
            );
        }
    }

    #[test]
    fn double_off_and_strategy_a_keep_the_original_jobs() {
        // Race time depends on the clock. Record both durations for cell jobs.
        type JobSig = (u32, u64, bool, bool, usize, Option<(f64, f64)>);
        static JOBS: Mutex<Vec<JobSig>> = Mutex::new(Vec::new());
        for (strategy, double) in [(Strategy::B, 0), (Strategy::Ab, 0), (Strategy::A, 2)] {
            let opts = Options {
                strategy,
                double,
                threads: 1,
                lane_workers: 3,
                cell_secs: 7.,
                max_k: 2,
                ..Default::default()
            };
            run(&rectangles(), &opts, Instant::now(), |_, job| {
                let target = job.target_length.is_some();
                JOBS.lock().unwrap().push((
                    job.n_sets,
                    job.seed,
                    job.warm_start.is_some(),
                    target,
                    job.workers,
                    (!target).then_some((job.explore_secs, job.compress_secs)),
                ));
                if target {
                    Err("race over".into())
                } else {
                    Ok(rotated(job.n_sets))
                }
            })
            .unwrap();
            let mut expected = Vec::new();
            if strategy != Strategy::A {
                let secs = Some((
                    opts.cell_secs * f64::from(DEFAULT_EXPLORE_TIME_RATIO),
                    opts.cell_secs * f64::from(DEFAULT_COMPRESS_TIME_RATIO),
                ));
                for k in 1..=2 {
                    expected.push((k, StripJob::default().seed, false, false, 3, secs));
                }
            }
            if strategy != Strategy::B {
                let target = if strategy == Strategy::A { 5 } else { 8 };
                expected.push((target, 0, true, true, 3, None));
            }
            assert_eq!(std::mem::take(&mut *JOBS.lock().unwrap()), expected);
        }
    }

    #[test]
    fn double_source_uses_width_per_set_then_larger_k() {
        for (single, pair, expected) in [(100., 199., 2), (100., 200., 2), (90., 199., 1)] {
            for weights in [[(single, 1), (pair, 2)], [(pair, 2), (single, 1)]] {
                assert_eq!(weights[double_source(&weights).unwrap()].1, expected);
            }
        }
        assert_eq!(double_source(&[]), None);
    }

    #[test]
    fn double_strict_improvement_and_time_reserve() {
        let warm = 1001.01;
        for (gain, accepted) in [
            (1.1e-6, true),
            (1e-6, false),
            (0.9e-6, false),
            (0., false),
            (-1., false),
        ] {
            assert_eq!(double_improves(warm, warm - gain), accepted);
        }
        let required = Duration::from_millis(17_500);
        assert!(!double_has_time(required - Duration::from_nanos(1), 2.5));
        assert!(double_has_time(required, 2.5));
        assert!(double_has_time(required + Duration::from_nanos(1), 2.5));
        let fractional = Duration::from_millis(16_060);
        assert!(double_has_time(fractional, 1.06));
        assert!(!double_has_time(fractional - Duration::from_nanos(1), 1.06));
    }

    #[test]
    fn double_knapsack_reuses_the_merged_cell() {
        let capacity = 400. + boxed_gap();
        assert_eq!(knapsack(&[(100., 1), (190., 2)], capacity, 10), [1, 1]);
        assert_eq!(knapsack(&[(100., 1)], capacity, 10), [0, 0, 0]);
    }

    // Horizontal 10 x 5 rectangles, with controllable margins and spacing.
    fn row(n: u32, left: f64, right: f64) -> StripResult {
        let mut strip = rotated(n);
        let step = (right - left - 10.) / f64::from((n - 1).max(1));
        for p in &mut strip.placements {
            p.theta = 0.;
            p.tx = left + f64::from(p.set_id - 1) * step;
        }
        strip.length = right;
        strip
    }

    fn double_search<'a>(inst: &Instance, opts: &'a Options, engine: Engine) -> Search<'a> {
        let stop = Instant::now() + Duration::from_secs(60);
        let cancel = Arc::new(AtomicBool::new(false));
        Search {
            inst: Arc::new(inst.clone()),
            opts,
            cells: Arc::new(Cells::default()),
            engine,
            live_lanes: LiveLanes::default(),
            attempt: Arc::new(Mutex::new(cancel.clone())),
            cancel,
            stop,
            drain_until: stop,
        }
    }

    #[test]
    fn double_winner_uses_extent_and_breaks_ties_by_lane() {
        let mut inst = rectangles();
        inst.l = 100.;
        for (other, expected_left) in [(95., 10.), (90., 10.), (89., 0.)] {
            for reverse in [false, true] {
                let mut results = vec![(0, row(2, 10., 100.)), (1, row(2, 0., other))];
                if reverse {
                    results.reverse();
                }
                let (width, winner) = double_winner(&inst, results).unwrap();
                assert_eq!(width, other.min(90.));
                assert_eq!(extent(&inst, &winner).0, expected_left);
            }
        }
    }

    #[test]
    fn double_ab_drains_slow_lane_before_race() {
        static ACTIVE: AtomicUsize = AtomicUsize::new(0);
        static PEAK: AtomicUsize = AtomicUsize::new(0);
        static RACE: AtomicUsize = AtomicUsize::new(0);
        let opts = Options {
            strategy: Strategy::Ab,
            max_k: 1,
            threads: 3,
            lane_workers: 1,
            pitch: false,
            deadline: 18.,
            double: 1,
            double_secs: 0.1,
            ..Default::default()
        };
        let out = run(&rectangles(), &opts, Instant::now(), |_, job| {
            let active = ACTIVE.fetch_add(1, Ordering::SeqCst) + 1;
            PEAK.fetch_max(active, Ordering::SeqCst);
            let result = if job.target_length.is_some() {
                RACE.fetch_add(1, Ordering::SeqCst);
                Err("race over".into())
            } else if job.warm_start.is_none() {
                Ok(row(1, 0., 10.))
            } else if job.seed == 101 {
                // Past the former 11.5 s cutoff, still before stop at 16.5 s.
                thread::sleep(Duration::from_secs(12));
                Ok(rotated(2))
            } else {
                Err("no improvement".into())
            };
            ACTIVE.fetch_sub(1, Ordering::SeqCst);
            result
        })
        .unwrap();
        assert_eq!((out.b_n, out.attempts), (6, 1));
        assert_eq!(RACE.load(Ordering::SeqCst), opts.lanes());
        assert!(PEAK.load(Ordering::SeqCst) <= opts.lanes());
        assert_eq!(out.live_lanes.count(), 0);
    }

    #[test]
    fn double_global_cancel_before_dispatch_preserves_cells() {
        static JOBS: AtomicUsize = AtomicUsize::new(0);
        let inst = rectangles();
        let opts = Options {
            double: 1,
            ..Default::default()
        };
        let search = double_search(&inst, &opts, |_, _| {
            JOBS.fetch_add(1, Ordering::SeqCst);
            Ok(rotated(2))
        });
        let mut cells = Cells::default();
        let cold = Solution {
            placements: row(1, 0., 10.).placements,
        };
        cells.add(&inst, 1, cold.clone());
        search.cancel.store(true, Ordering::Release);
        search.double_cells(&mut cells).unwrap();
        assert_eq!(JOBS.load(Ordering::SeqCst), 0);
        assert_eq!(cells.weights, [(10., 1)]);
        assert_eq!(cells.solutions.len(), 1);
        assert_eq!(emit(&inst, &cells.solutions[0]), emit(&inst, &cold));
    }

    #[test]
    fn double_running_lane_observes_global_cancel() {
        static STARTED: AtomicBool = AtomicBool::new(false);
        static CANCELLED: AtomicBool = AtomicBool::new(false);
        let opts = Options {
            max_k: 1,
            threads: 1,
            pitch: false,
            warm: Warm::Tiling,
            double: 2,
            ..Default::default()
        };
        let mut search = double_search(&rectangles(), &opts, |_, job| {
            if job.warm_start.is_none() {
                return Ok(row(1, 0., 10.));
            }
            STARTED.store(true, Ordering::Release);
            let start = Instant::now();
            while !job.cancel.load(Ordering::Acquire) && start.elapsed() < Duration::from_secs(2) {
                thread::sleep(Duration::from_millis(5));
            }
            CANCELLED.store(job.cancel.load(Ordering::Acquire), Ordering::Release);
            Err("cancelled".into())
        });
        let cancel = search.cancel.clone();
        thread::scope(|scope| {
            scope.spawn(|| {
                let start = Instant::now();
                while !STARTED.load(Ordering::Acquire) {
                    assert!(start.elapsed() < Duration::from_secs(2));
                    thread::sleep(Duration::from_millis(5));
                }
                cancel.store(true, Ordering::Release);
            });
            assert_eq!(search.cells().unwrap().unwrap().0, 4);
        });
        assert!(CANCELLED.load(Ordering::Acquire));
        assert_eq!(search.live_lanes.count(), 0);
        assert_eq!(search.cells.weights, [(10., 1)]);
    }

    #[test]
    fn double_normalizes_offset_lane_before_validation_and_ranking() {
        let opts = Options {
            max_k: 1,
            threads: 3,
            lane_workers: 1,
            pitch: false,
            warm: Warm::Tiling,
            double: 1,
            ..Default::default()
        };
        let mut search = double_search(&rectangles(), &opts, |inst, job| {
            let Some(placements) = &job.warm_start else {
                return Ok(row(1, 0., 10.));
            };
            let warm = Solution {
                placements: placements.clone(),
            };
            let (lo, hi) = extent(inst, &warm);
            assert_eq!(lo, 0.);
            assert!((hi - 21.01).abs() < 1e-8);
            let mut strip = rotated(2);
            if job.seed == 101 {
                for p in &mut strip.placements {
                    p.tx += 34.;
                }
                strip.length += 34.; // 34..45.01 extends past the 44-wide sheet.
            } else {
                strip.placements[1].tx = 18.;
                strip.length = 18.;
            }
            Ok(strip)
        });
        search.cells().unwrap().unwrap();
        let (lo, hi) = extent(&search.inst, &search.cells.solutions[1]);
        assert_eq!(lo, 0.);
        assert!((hi - 11.01).abs() < 1e-9, "winning right edge: {hi}");
    }

    #[test]
    fn double_skips_invalid_and_incomplete_results_before_ranking() {
        let opts = Options {
            max_k: 1,
            threads: 4,
            lane_workers: 1,
            pitch: false,
            warm: Warm::Tiling,
            double: 1,
            ..Default::default()
        };
        let mut search = double_search(&rectangles(), &opts, |_, job| {
            match job.seed {
                1 => Ok(row(1, 0., 10.)),
                101 => Ok(rotated(1)), // valid, but only one set
                102 => {
                    let mut invalid = rotated(3);
                    invalid.placements[2].ty = -1.; // two valid sets plus a violation
                    Ok(invalid)
                }
                _ => {
                    let mut valid = rotated(2);
                    valid.placements[1].tx = 18.;
                    valid.length = 18.;
                    Ok(valid)
                }
            }
        });
        search.cells().unwrap().unwrap();
        assert_eq!(search.cells.weights, [(10., 1), (18., 2)]);
    }

    #[test]
    fn double_chains_the_winning_region_and_keeps_both_levels() {
        static JOBS: Mutex<Vec<StripJob>> = Mutex::new(Vec::new());
        let mut inst = rectangles();
        inst.l = 2100.;
        let opts = Options {
            max_k: 2,
            double: 2,
            double_secs: 3.5,
            threads: 10,
            lane_workers: 3,
            pitch: false,
            warm: Warm::Tiling,
            ..Default::default()
        };
        let mut search = double_search(&inst, &opts, |_, job| {
            JOBS.lock().unwrap().push(job.clone());
            match job.seed {
                1 if job.n_sets == 2 => Ok(row(2, 20., 520.)),
                101 => Ok(row(4, 0., 990.)),
                102 => Ok(row(4, 20., 1005.)), // shortest despite the right margin
                103 => Ok(row(4, 0., 1000. + boxed_gap())),
                201..=203 => Ok(row(8, 0., 1900.)),
                _ => Err("no cell".into()),
            }
        });
        search.cells().unwrap().unwrap();
        assert_eq!(search.cells.weights, [(500., 2), (985., 4), (1900., 8)]);
        for (region, n) in search.cells.solutions[1..].iter().zip([4, 8]) {
            let ids: Vec<_> = region.placements.iter().map(|p| p.set_id).collect();
            assert_eq!(ids, (1..=n).collect::<Vec<_>>());
            assert!(region.placements.iter().all(|p| p.type_idx == 0));
        }
        let mut jobs = std::mem::take(&mut *JOBS.lock().unwrap());
        jobs.sort_by_key(|j| j.seed);
        assert_eq!(jobs.len(), 8);
        for (i, job) in jobs[2..].iter().enumerate() {
            let level = i / 3 + 1;
            let (n, width, step) = if level == 1 {
                (4, 500., 490.)
            } else {
                (8, 985., 325.)
            };
            assert_eq!(job.n_sets, n);
            let poses = job.warm_start.as_ref().unwrap();
            // One horizontal rectangle per set. Check both copies independently
            // of the tiler, including their IDs and the winner's internal spacing.
            assert_eq!(poses.len(), n as usize);
            let half = n as usize / 2;
            for (index, p) in poses.iter().enumerate() {
                let x =
                    (index / half) as f64 * (width + boxed_gap()) + (index % half) as f64 * step;
                assert_eq!(p.set_id, index as u32 + 1);
                assert_eq!((p.type_idx, p.theta, p.ty), (0, 0., 0.));
                assert!((p.tx - x).abs() < 1e-9);
            }
            assert_eq!(job.seed, (100 * level + i % 3 + 1) as u64);
            assert_eq!(job.workers, 3);
            assert_eq!(job.target_length, None);
            assert!(Arc::ptr_eq(&job.cancel, &search.cancel));
            assert_eq!(
                job.explore_secs,
                3.5 * f64::from(DEFAULT_EXPLORE_TIME_RATIO)
            );
            assert_eq!(
                job.compress_secs,
                3.5 * f64::from(DEFAULT_COMPRESS_TIME_RATIO)
            );
        }
    }

    #[test]
    fn double_improves_boxed_count_and_reaches_pitch_and_warm_tiling() {
        fn engine(_: &Instance, job: &StripJob) -> Result<StripResult, String> {
            Ok(if job.warm_start.is_none() {
                row(1, 0., 10.)
            } else {
                rotated(2)
            })
        }
        let inst = rectangles();
        let mut opts = Options {
            strategy: Strategy::B,
            warm: Warm::Tiling,
            pitch: false,
            max_k: 1,
            threads: 1,
            ..Default::default()
        };
        let cold = run(&inst, &opts, Instant::now(), engine).unwrap();
        opts.double = 1;
        let merged = run(&inst, &opts, Instant::now(), engine).unwrap();
        assert_eq!((cold.b_n, merged.b_n), (4, 6));
        for pitch in [false, true] {
            opts.pitch = pitch;
            let mut search = double_search(&inst, &opts, engine);
            search.cells().unwrap().unwrap();
            let cells = &search.cells;
            assert_eq!(cells.weights.len(), 2);
            if pitch {
                assert_eq!(cells.variants.len(), 4);
                for i in [1, 3] {
                    let (k, width) = cells.variants[i];
                    assert_eq!(k, 2);
                    assert!((width - 11.01).abs() < 1e-9);
                }
            }
            let warm = cells.warm_tiling(&inst, 2).unwrap();
            assert!((extent(&inst, &warm).1 - 11.01).abs() < 1e-9);
        }
    }

    #[test]
    fn double_checks_area_bound_before_dispatch() {
        static JOBS: Mutex<Vec<u64>> = Mutex::new(Vec::new());
        // A synthetic narrow cold pair isolates the area guard from the
        // width guard. A valid pair fitting twice would also fit by area.
        for (length, limit, dispatch) in [(35., 3, false), (40., 4, true)] {
            let mut inst = rectangles();
            inst.l = length;
            inst.w = 5.;
            assert_eq!(inst.n_max(), limit);
            let opts = Options {
                threads: 1,
                double: 1,
                ..Default::default()
            };
            let search = double_search(&inst, &opts, |_, job| {
                JOBS.lock().unwrap().push(job.seed);
                Err("no improvement".into())
            });
            let mut cells = Cells::default();
            cells.add(
                &inst,
                2,
                Solution {
                    placements: rotated(2).placements,
                },
            );
            search.double_cells(&mut cells).unwrap();
            let jobs = std::mem::take(&mut *JOBS.lock().unwrap());
            assert_eq!(jobs, if dispatch { vec![101] } else { vec![] });
            assert_eq!(cells.weights.len(), 1);
        }
    }

    #[test]
    fn double_stops_before_dispatch_and_preserves_accepted_cells() {
        static JOBS: Mutex<Vec<u64>> = Mutex::new(Vec::new());
        let merged = Solution {
            placements: rotated(2).placements,
        };
        let exact = extent(&rectangles(), &tile(&rectangles(), &[merged], &[0, 0])).1;
        for (case, l, levels, next) in [
            ("level limit", 44., 1, false),
            ("cancelled", 44., 2, false),
            ("reserve", 44., 2, false),
            ("too wide", exact - 1e-6, 2, false),
            ("exact fit", exact, 2, true),
        ] {
            let mut inst = rectangles();
            inst.l = l;
            let opts = Options {
                threads: 1,
                max_k: 1,
                double: levels,
                double_secs: if case == "reserve" { 56. } else { 1. },
                warm: Warm::Tiling,
                pitch: false,
                ..Default::default()
            };
            static CANCEL: AtomicBool = AtomicBool::new(false);
            CANCEL.store(case == "cancelled", Ordering::Release);
            let mut search = double_search(&inst, &opts, |_, job| {
                JOBS.lock().unwrap().push(job.seed);
                match job.seed {
                    1 => Ok(row(1, 0., 10.)),
                    101 => {
                        if CANCEL.load(Ordering::Acquire) {
                            job.cancel.store(true, Ordering::Release);
                        }
                        Ok(rotated(2))
                    }
                    _ => Err("no further improvement".into()),
                }
            });
            search.cells().unwrap().unwrap();
            let mut expected = vec![1];
            if case != "reserve" {
                expected.push(101);
            }
            if next {
                expected.push(201);
            }
            assert_eq!(
                std::mem::take(&mut *JOBS.lock().unwrap()),
                expected,
                "{case}"
            );
            assert_eq!(search.cells.weights.len(), expected.len().min(2), "{case}");
        }
    }

    #[test]
    fn double_does_not_fall_back_to_another_cold_cell() {
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        let mut inst = rectangles();
        inst.l = 39.;
        let opts = Options {
            threads: 1,
            max_k: 2,
            double: 2,
            pitch: false,
            warm: Warm::Tiling,
            ..Default::default()
        };
        for empty in [true, false] {
            let engine: Engine = if empty {
                |_, _| {
                    CALLS.fetch_add(1, Ordering::Relaxed);
                    Err("no cold result".into())
                }
            } else {
                |_, job| {
                    CALLS.fetch_add(1, Ordering::Relaxed);
                    // The better pair spans 19, so only the single can double.
                    Ok(match job.n_sets {
                        1 => row(1, 0., 10.),
                        _ => row(2, 40., 59.),
                    })
                }
            };
            let mut search = double_search(&inst, &opts, engine);
            search.cells().unwrap().unwrap();
            assert_eq!(CALLS.swap(0, Ordering::Relaxed), 2);
            assert_eq!(search.cells.weights.len(), if empty { 0 } else { 2 });
        }
    }

    #[test]
    fn double_skips_failed_lanes_without_retry_and_stops_on_rejection() {
        static JOBS: Mutex<Vec<u64>> = Mutex::new(Vec::new());
        static CASE: Mutex<&str> = Mutex::new("");
        let opts = Options {
            max_k: 1,
            threads: 3,
            lane_workers: 1,
            double: 3,
            pitch: false,
            warm: Warm::Tiling,
            ..Default::default()
        };
        for (case, accepted) in [
            ("all fail", false),
            ("all reject", false),
            ("unchanged", false),
            ("mixed reject", true),
            ("panic", true),
        ] {
            *CASE.lock().unwrap() = case;
            let mut search = double_search(&rectangles(), &opts, |_, job| {
                JOBS.lock().unwrap().push(job.seed);
                let case = *CASE.lock().unwrap();
                match (job.seed, case) {
                    (1, _) => Ok(row(1, 0., 10.)),
                    (101, "panic") => panic!("simulated merge panic"),
                    (101, "mixed reject") | (101 | 102, "all reject") => {
                        Err("warm start: rejected".into())
                    }
                    (102, "mixed reject" | "panic") => Ok(rotated(2)),
                    (_, "all fail") => Err("engine failed".into()),
                    _ => Ok(StripResult {
                        placements: job.warm_start.clone().unwrap(),
                        ..rotated(job.n_sets)
                    }),
                }
            });
            search.cells().unwrap().unwrap();
            let mut jobs = std::mem::take(&mut *JOBS.lock().unwrap());
            jobs.sort_unstable();
            let mut expected = vec![1, 101, 102];
            if accepted {
                expected.extend([201, 202]);
            }
            assert_eq!(jobs, expected, "{case}");
            assert_eq!(
                search.cells.weights.len(),
                1 + usize::from(accepted),
                "{case}"
            );
        }
    }

    mod shrink_tests {
        use super::*;
        use clap::Parser;

        #[derive(Parser)]
        struct Cli {
            #[command(flatten)]
            opts: Options,
        }

        #[test]
        fn flags_and_disabled_validation() {
            let mut opts = Cli::parse_from(["test"]).opts;
            assert_eq!((opts.shrink, opts.shrink_secs), (false, 20.));
            assert_eq!(opts.shrink_plan, ShrinkPlan::Shortest);
            assert_eq!(
                Cli::parse_from(["test", "--shrink-plan", "min-need"])
                    .opts
                    .shrink_plan,
                ShrinkPlan::MinNeed
            );
            assert!(Cli::try_parse_from(["test", "--shrink-plan", "other"]).is_err());
            assert!(!Cli::parse_from(["test", "--shrink", "false"]).opts.shrink);
            let enabled =
                Cli::parse_from(["test", "--shrink", "true", "--shrink-secs", "5.5"]).opts;
            assert_eq!((enabled.shrink, enabled.shrink_secs), (true, 5.5));
            opts.deadline = 0.;
            for secs in [f64::NAN, -1., f64::INFINITY] {
                opts.shrink_secs = secs;
                assert!(
                    solve(&rectangles(), &opts)
                        .unwrap_err()
                        .starts_with("invalid time:")
                );
            }
        }

        #[test]
        fn min_need_counts_only_constructed_plans_including_duplicates() {
            for (q, copies) in [
                (0, vec![]),
                (1, vec![1]),
                (2, vec![1, 2]),
                (3, vec![1, 2, 3]),
                (4, vec![2, 3, 4]),
            ] {
                assert_eq!(shrink_copies(q).collect::<Vec<_>>(), copies);
            }
            let weights = [(100., 2), (160., 3), (10., 7)];
            // T=6: one 2-set cell leaves four (two more copies), two leave
            // two, three leave zero. One or two 3-set cells also work.
            let (pick, count) = select_shrink_plan(&weights, 6, 300., ShrinkPlan::MinNeed).unwrap();
            assert_eq!(count, 6);
            assert_eq!((pick.plan, pick.alt), (vec![0; 3], false));
            // T=4: one 3-set cell leaves an unreachable remainder.
            let (_, count) = select_shrink_plan(&weights, 4, 200., ShrinkPlan::MinNeed).unwrap();
            assert_eq!(count, 3);
            assert!(select_shrink_plan(&weights, 1, 100., ShrinkPlan::MinNeed).is_none());
        }

        #[test]
        fn min_need_ranks_complete_plans_by_relative_shrink() {
            let weights = [(100., 1), (395., 4)];
            let (short, count) =
                select_shrink_plan(&weights, 6, 590., ShrinkPlan::Shortest).unwrap();
            assert_eq!(
                (short.alt, count, short.source, short.repeats),
                (false, 1, 0, 2)
            );
            assert!((short.need - 3.51).abs() < 1e-8);
            let (pick, count) = select_shrink_plan(&weights, 6, 590., ShrinkPlan::MinNeed).unwrap();
            // The first winning prefix has four copies. The remainder reuses A twice.
            assert_eq!(
                (pick.alt, count, pick.source, pick.repeats),
                (true, 5, 0, 6)
            );
            assert_eq!(pick.plan, [0; 6]);
            assert!((pick.need - 15.05 / 6.).abs() < 1e-8);

            let weights = [(100., 1), (150., 2)];
            let (pick, count) = select_shrink_plan(&weights, 7, 550., ShrinkPlan::MinNeed).unwrap();
            assert_eq!(
                (pick.alt, count, pick.source, pick.repeats),
                (false, 7, 1, 3)
            );
            assert!((pick.need - 1.01).abs() < 1e-8);
            assert_eq!(pick.plan, exact_plan(&weights, 7).unwrap());

            let weights = [(1000., 8), (100., 3), (801. - 2. * boxed_gap(), 2)];
            // Forcing F leaves two As, which dominate F as the shrink source.
            let mut plan = vec![2];
            plan.extend(exact_plan(&weights, 6).unwrap());
            let alt = ShrinkCandidate::new(&weights, plan, 995., true);
            assert_eq!((alt.source, alt.repeats), (1, 2));
            assert!((alt.need - 3.).abs() < 1e-9);
            // W needs 5/1000, beating 3/100. At L=1100 both fit and W
            // still wins on total despite the more negative score of 2A+F.
            for length in [995., 1000., 1100.] {
                let (pick, _) =
                    select_shrink_plan(&weights, 8, length, ShrinkPlan::MinNeed).unwrap();
                assert_eq!((pick.plan, pick.alt), (vec![0], false));
                assert!((pick.need - (1000. - length)).abs() < 1e-9);
            }
        }

        #[test]
        fn min_need_breaks_ties_by_total_source_then_generation_order() {
            let weights = [(100., 1), (150., 2)];
            // At L=200, (3A-L)/300 == (A+B-L)/150. The shorter plan
            // wins even though its source has the higher index.
            let short = ShrinkCandidate::new(&weights, vec![0, 1], 200., false);
            let long = ShrinkCandidate::new(&weights, vec![0; 3], 200., true);
            assert_eq!(short.need / 150., long.need / 100.);
            assert!(short.precedes(&long, &weights, 200.));
            let (pick, _) =
                select_shrink_plan(&weights, 3, 200. - 1e-10, ShrinkPlan::MinNeed).unwrap();
            assert_eq!(pick.plan, [0; 3]); // A tiny score advantage still wins.

            let weights = [(100., 1), (100., 1)];
            for length in [99., 101.] {
                let first = ShrinkCandidate::new(&weights, vec![1], length, false);
                let later = ShrinkCandidate::new(&weights, vec![0], length, true);
                assert!(later.precedes(&first, &weights, length));
                assert!(!first.precedes(&later, &weights, length));
            }

            // Forcing two As leaves B+A in exact_plan order. Forcing three
            // As produces the same score, total and source, but a different order.
            let weights = [(110., 1), (200., 2), (399., 4)];
            let (pick, _) = select_shrink_plan(&weights, 7, 698., ShrinkPlan::MinNeed).unwrap();
            assert_eq!(pick.plan, [1, 1, 0, 1]);
        }

        #[test]
        fn admission_and_source_priority() {
            let weights = [(60., 2), (100., 3), (90., 3)];
            assert_eq!(shrink_source(&weights, &[1, 0, 0]), (0, 2));
            assert_eq!(shrink_source(&weights, &[0, 0, 1]), (0, 2));
            assert_eq!(shrink_source(&weights, &[0, 1]), (1, 1));
            assert_eq!(shrink_source(&weights, &[1, 0]), (1, 1));
            assert_eq!(shrink_source(&weights, &[2, 1]), (1, 1));
            assert_eq!(shrink_source(&weights, &[1, 2]), (1, 1));
            for (strategy, reserve) in [(Strategy::B, 0), (Strategy::Ab, 10)] {
                let mut opts = options();
                opts.strategy = strategy;
                let min = Duration::from_secs(reserve + 3);
                assert_eq!(shrink_time(&opts, min - Duration::from_nanos(1)), None);
                assert_eq!(shrink_time(&opts, min), Some(3.));
                assert_eq!(shrink_time(&opts, min + Duration::from_secs(1)), Some(4.));
                assert_eq!(
                    shrink_time(&opts, Duration::from_secs(60)),
                    Some(opts.shrink_secs)
                );
            }
        }

        fn options() -> Options {
            Options {
                strategy: Strategy::B,
                shrink: true,
                shrink_secs: 5.5,
                threads: 1,
                lane_workers: 3,
                progress: Some(Arc::default()),
                ..Default::default()
            }
        }

        fn pair(left: f64, width: f64) -> StripResult {
            let mut strip = row(2, left, left + width);
            strip.placements[1].set_id = 1;
            strip
        }

        fn upright_pair(width: f64) -> StripResult {
            let mut cell = rotated(2);
            cell.length = width;
            cell.placements[1].tx = width;
            cell
        }

        fn two_sets(width: f64) -> StripResult {
            let mut strip = pair(0., 60.);
            for mut p in pair(width - 60., 60.).placements {
                p.set_id = 2;
                strip.placements.push(p);
            }
            strip.length = width;
            strip
        }

        fn region(strip: StripResult) -> Solution {
            Solution {
                placements: strip.placements,
            }
        }

        fn fixture(length: f64, n: usize) -> (Instance, Cells, BestStore) {
            let mut inst = rectangles();
            inst.l = length;
            inst.types[0].qty = 2;
            let mut cells = Cells::default();
            cells.add(&inst, 1, region(pair(0., 100.)));
            let initial = tile(&inst, &[region(pair(0., 50.))], &vec![0; n]);
            let incumbent = checked(&inst, initial).unwrap();
            assert_eq!(incumbent.0, n);
            (inst, cells, BestStore::new(Instant::now(), n, incumbent.1))
        }

        fn assert_best(inst: &Instance, best: &BestStore, n: usize, width: f64) {
            let best = best.0.lock().unwrap();
            assert_eq!(best.n, n);
            let report = validate(inst, &emit(inst, &best.solution), Mode::Strict).unwrap();
            assert_eq!((report.ne, report.n_valid), (0, n));
            let (lo, hi) = extent(inst, &best.solution);
            assert!(
                lo.abs() < 1e-9 && (hi - width).abs() < 1e-7,
                "extent {lo}..{hi}"
            );
        }

        #[test]
        fn shrink_plan_paths() {
            static JOBS: Mutex<Vec<(u32, f64)>> = Mutex::new(Vec::new());
            for mode in [ShrinkPlan::Shortest, ShrinkPlan::MinNeed] {
                let mut opts = options();
                opts.shrink_plan = mode;
                let (inst, mut cells, best) = fixture(489.5, 4);
                cells.add(&inst, 2, region(two_sets(200.)));
                let original = cells
                    .solutions
                    .iter()
                    .map(|s| emit(&inst, s))
                    .collect::<Vec<_>>();
                let search = double_search(&inst, &opts, |_, job| {
                    JOBS.lock()
                        .unwrap()
                        .push((job.n_sets, job.target_length.unwrap()));
                    Ok(pair(0., 97.))
                });
                search.shrink(&cells, &best).unwrap();
                let jobs = std::mem::take(&mut *JOBS.lock().unwrap());
                if mode == ShrinkPlan::Shortest {
                    assert!(jobs.is_empty());
                    assert_best(&inst, &best, 4, 203.03);
                } else {
                    assert_eq!(jobs.len(), 1);
                    assert_eq!(jobs[0].0, 1);
                    assert!((jobs[0].1 - 97.092).abs() < 1e-8);
                    assert_best(&inst, &best, 5, 489.04);
                    let winner = best.0.lock().unwrap();
                    for set in winner.solution.placements.chunks_exact(2) {
                        assert!((set[1].tx - set[0].tx - 87.).abs() < 1e-8);
                    }
                }
                assert_eq!(cells.weights, [(100., 1), (200., 2)]);
                assert_eq!(cells.solutions.len(), original.len());
                for (cell, before) in cells.solutions.iter().zip(original) {
                    assert_eq!(emit(&inst, cell), before);
                }

                // Exercise baseline dispatch and direct retile without time admission.
                let total = 4. * (100. + boxed_gap()) - boxed_gap();
                for length in [total - 4., total] {
                    let (inst, cells, best) = fixture(length, 3);
                    if length == total {
                        opts.shrink_secs = 0.;
                    }
                    let search = double_search(&inst, &opts, |_, _| Err("miss".into()));
                    search.shrink(&cells, &best).unwrap();
                    assert_eq!(
                        best.0.lock().unwrap().n,
                        if length == total { 4 } else { 3 }
                    );
                }
            }
        }

        #[test]
        fn shrink_plan_debug_suffix_only_on_min_need_dispatch_and_direct() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "solve::tests::shrink_tests::shrink_plan_paths",
                    "--nocapture",
                ])
                .env("HPFN_DEBUG", "1")
                .output()
                .unwrap();
            let log = String::from_utf8_lossy(&output.stderr);
            assert!(output.status.success(), "{log}");
            let lines: Vec<_> = log
                .lines()
                .filter(|s| s.starts_with("hpfn-debug: shrink"))
                .collect();
            let dispatch = "hpfn-debug: shrink target=4 k=1 m=4 width=100 need=1 qualified=false accepted=false";
            let direct = "hpfn-debug: shrink direct target=4 accepted=true";
            let skip = "hpfn-debug: shrink skip target=5 reason=need-too-large";
            let gap = boxed_gap();
            let need = ((0..5).map(|_| 100. + gap).sum::<f64>() - gap - 489.5) / 5.;
            assert_eq!(
                lines,
                [
                    skip,
                    dispatch,
                    direct,
                    skip,
                    &format!(
                        "hpfn-debug: shrink target=5 k=1 m=5 width=100 need={need} qualified=true accepted=true plan=alt cands=6"
                    ),
                    "hpfn-debug: shrink skip target=6 reason=need-too-large",
                    &format!("{dispatch} plan=shortest cands=4"),
                    &format!("{direct} plan=shortest cands=4"),
                    skip,
                ]
            );
        }

        #[test]
        fn leverage_offsets_and_chaining_keep_the_pitch_cache_private() {
            static JOBS: Mutex<Vec<StripJob>> = Mutex::new(Vec::new());
            for (length, n, left) in [
                (400., 3, 0.),
                (400., 3, 20.),
                (4100., 40, 0.),
                (4100., 40, 20.),
            ] {
                let (inst, mut cells, best) = fixture(length, n);
                cells.solutions[0] = region(pair(left, 100.));
                let opts = options();
                let mut search = double_search(&inst, &opts, |_, job| {
                    JOBS.lock().unwrap().push(job.clone());
                    let origin = job.warm_start.as_ref().unwrap()[0].tx;
                    if job.target_length.unwrap() - origin >= 99. {
                        Ok(pair(if origin == 0. { 0. } else { 70. }, 99.))
                    } else {
                        Err("target too short".into())
                    }
                });
                cells.prepare_pitch(&inst, search.stop).unwrap();
                let pitches = cells.pitches.clone();
                let warm = emit(&inst, &cells.warm_tiling(&inst, 2).unwrap());
                search.cells = Arc::new(cells);
                search.shrink(&search.cells, &best).unwrap();
                let jobs = std::mem::take(&mut *JOBS.lock().unwrap());
                assert_eq!(jobs.len(), if n == 3 { 1 } else { 2 });
                for (round, job) in jobs.iter().enumerate() {
                    let m = (n + 1 + round) as f64;
                    let origin = if round == 0 { left } else { 0. };
                    let width = if round == 0 { 100. } else { 99. };
                    let target = origin + (length - (m - 1.) * boxed_gap()) / m;
                    assert!((job.target_length.unwrap() - target).abs() < 1e-9);
                    assert_eq!(
                        (job.n_sets, job.seed, job.workers),
                        (1, 1 + 1000 * round as u64, 3)
                    );
                    assert_eq!((job.explore_secs, job.compress_secs), (5.5, 0.));
                    let poses = job.warm_start.as_ref().unwrap();
                    assert_eq!(
                        (poses.len(), poses[0].tx, poses[1].tx),
                        (2, origin, origin + width - 10.)
                    );
                }
                if n == 3 {
                    assert!((jobs[0].target_length.unwrap() - left - 99.2425).abs() < 1e-8);
                    assert_best(&inst, &best, 4, 399.03);
                } else {
                    assert_best(&inst, &best, 41, 4099.4);
                    assert!(!Arc::ptr_eq(&jobs[0].cancel, &jobs[1].cancel));
                    assert!(!jobs[1].cancel.load(Ordering::Acquire));
                }
                assert!(jobs[0].cancel.load(Ordering::Acquire));
                let progress = opts.progress.as_ref().unwrap().lock().unwrap();
                assert_eq!((progress.phase, progress.best_n), ("shrink", n + 1));
                assert_eq!(search.cells.weights, [(100., 1)]);
                assert_eq!(search.cells.solutions.len(), 2);
                assert_eq!(search.cells.pitches, pitches);
                assert_eq!(
                    emit(&inst, &search.cells.warm_tiling(&inst, 2).unwrap()),
                    warm
                );
            }
        }

        #[test]
        fn skips_and_three_percent_boundary() {
            static JOBS: Mutex<Vec<(f64, Option<f64>)>> = Mutex::new(Vec::new());
            for case in ["exact", "above", "cancel", "time", "no-plan", "area", "cap"] {
                let (mut inst, mut cells, best) = fixture(400., 3);
                let mut opts = options();
                match case {
                    "exact" | "above" => {
                        inst.l = 4. * (100. + boxed_gap()) - boxed_gap() - 12.;
                        if case == "above" {
                            inst.l -= 1e-7;
                        }
                        opts.shrink_secs = 3.;
                    }
                    "time" => opts.shrink_secs = 2.999,
                    "no-plan" => cells.weights[0].1 = 3,
                    "area" => {
                        inst.w = 0.8;
                        assert_eq!(inst.n_max(), 3);
                    }
                    "cap" => {
                        inst.l = 2_000_000.;
                        assert!(inst.n_max() > PLAN_CAP);
                        best.0.lock().unwrap().n = PLAN_CAP;
                    }
                    _ => {}
                }
                let search = double_search(&inst, &opts, |_, job| {
                    JOBS.lock()
                        .unwrap()
                        .push((job.explore_secs, job.target_length));
                    Err("miss".into())
                });
                if case == "cancel" {
                    search.cancel.store(true, Ordering::Release);
                }
                let initial = best.0.lock().unwrap().n;
                search.shrink(&cells, &best).unwrap();
                let jobs = std::mem::take(&mut *JOBS.lock().unwrap());
                if case == "exact" {
                    assert_eq!(jobs, [(3., Some(97.))]);
                } else {
                    assert!(jobs.is_empty(), "{case}");
                }
                assert_eq!(best.0.lock().unwrap().n, initial);
            }
        }

        #[test]
        fn plan_cap_reports_at_limit_before_planning() {
            // Both the cap guard and exact_plan can stop without dispatching.
            // Capture the real reason without changing other tests' environment.
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "solve::tests::shrink_tests::skips_and_three_percent_boundary",
                    "--nocapture",
                ])
                .env("HPFN_DEBUG", "1")
                .output()
                .unwrap();
            let log = String::from_utf8_lossy(&output.stderr);
            assert!(output.status.success(), "{log}");
            let expected = format!(
                "hpfn-debug: shrink skip target={} reason=at-limit",
                PLAN_CAP + 1
            );
            assert!(log.lines().any(|line| line == expected), "{log}");
        }

        #[test]
        fn direct_retile_and_cutoff_do_not_consume_a_round() {
            static SEEDS: Mutex<Vec<u64>> = Mutex::new(Vec::new());
            for case in ["zero", "negative", "cutoff", "chain"] {
                let n = if case == "chain" { 40 } else { 3 };
                let length = (0..=n).map(|_| 100. + boxed_gap()).sum::<f64>() - boxed_gap();
                let (inst, cells, best) = fixture(length + f64::from(case == "negative"), n);
                let opts = options();
                let mut search = double_search(&inst, &opts, |_, job| {
                    SEEDS.lock().unwrap().push(job.seed);
                    Err("no further gain".into())
                });
                if case == "cutoff" {
                    search.drain_until = Instant::now();
                }
                search.shrink(&cells, &best).unwrap();
                let seeds = std::mem::take(&mut *SEEDS.lock().unwrap());
                assert_eq!(seeds, if case == "chain" { vec![1] } else { vec![] });
                if case == "cutoff" {
                    assert_best(&inst, &best, 3, 152.02);
                } else {
                    assert_best(&inst, &best, n + 1, length);
                }
            }
        }

        #[test]
        fn repair_losing_one_set_rejects_both_retile_paths() {
            static CALLS: AtomicUsize = AtomicUsize::new(0);
            for (direct, shrink_plan) in [
                (true, ShrinkPlan::Shortest),
                (false, ShrinkPlan::Shortest),
                (true, ShrinkPlan::MinNeed),
                (false, ShrinkPlan::MinNeed),
            ] {
                let (inst, mut cells, best) = fixture(if direct { 405. } else { 400. }, 4);
                cells.solutions[0].placements[0].ty = -2.;
                cells.add(&inst, 2, region(two_sets(150.)));
                let opts = Options {
                    shrink_plan,
                    ..options()
                };
                let search = double_search(&inst, &opts, |_, _| {
                    CALLS.fetch_add(1, Ordering::Relaxed);
                    Ok(two_sets(148.))
                });
                let plan = exact_plan(&cells.weights, 5).unwrap();
                let mut retiled = cells.solutions.clone();
                if !direct {
                    retiled[1] = region(two_sets(148.));
                }
                let repaired = checked(&inst, tile(&inst, &retiled, &plan)).unwrap();
                assert_eq!(repaired.0, 4);
                search.shrink(&cells, &best).unwrap();
                assert_eq!(CALLS.swap(0, Ordering::Relaxed), usize::from(!direct));
                assert_eq!(
                    search.attempt.lock().unwrap().load(Ordering::Acquire),
                    !direct
                );
                assert_best(&inst, &best, 4, 203.03);
            }
        }

        #[test]
        fn strategies_doubling_and_disabled_job_lists() {
            for args in [vec!["test"], vec!["test", "--shrink-plan", "shortest"]] {
                check_job_lists(Cli::parse_from(args).opts.shrink_plan);
            }
        }

        fn check_job_lists(shrink_plan: ShrinkPlan) {
            type JobSig = (u32, u64, bool, Option<f64>, usize, Option<(f64, f64)>);
            static JOBS: Mutex<Vec<JobSig>> = Mutex::new(Vec::new());
            let mut inst = rectangles();
            inst.l = 49.5;
            for pitch in [false, true] {
                for strategy in [Strategy::A, Strategy::B, Strategy::Ab] {
                    for (shrink, double) in [(false, 0), (false, 1), (true, 0), (true, 1)] {
                        let opts = Options {
                            strategy,
                            pitch,
                            shrink,
                            shrink_plan,
                            double,
                            max_k: 1,
                            ..options()
                        };
                        let out = run(&inst, &opts, Instant::now(), |inst, job| {
                            let race = job.target_length == Some(inst.l);
                            JOBS.lock().unwrap().push((
                                job.n_sets,
                                job.seed,
                                job.warm_start.is_some(),
                                job.target_length,
                                job.workers,
                                (!race).then_some((job.explore_secs, job.compress_secs)),
                            ));
                            if race {
                                return Err("done".into());
                            }
                            if job.n_sets == 1 {
                                return Ok(row(1, 0., 10.));
                            }
                            Ok(upright_pair(if job.target_length.is_none() {
                                16.
                            } else {
                                15.5
                            }))
                        })
                        .unwrap();
                        let mut expected = Vec::new();
                        let times = |secs| {
                            Some((
                                secs * f64::from(DEFAULT_EXPLORE_TIME_RATIO),
                                secs * f64::from(DEFAULT_COMPRESS_TIME_RATIO),
                            ))
                        };
                        let mut b = 0;
                        if strategy != Strategy::A {
                            b = 4;
                            expected.push((
                                1,
                                StripJob::default().seed,
                                false,
                                None,
                                3,
                                times(opts.cell_secs),
                            ));
                            if double > 0 {
                                b = 5;
                                expected.push((2, 101, true, None, 3, times(opts.double_secs)));
                            }
                            if shrink && double > 0 {
                                let target = (inst.l - 2. * boxed_gap()) / 3.;
                                expected.push((2, 1, true, Some(target), 3, Some((5.5, 0.))));
                            }
                        }
                        let n = if shrink && double > 0 && strategy != Strategy::A {
                            6
                        } else {
                            b.max(4)
                        };
                        if strategy != Strategy::B {
                            expected.push((n as u32 + 1, 0, true, Some(inst.l), 3, None));
                        }
                        let jobs = std::mem::take(&mut *JOBS.lock().unwrap());
                        assert_eq!(jobs.len(), expected.len(), "{strategy:?} {pitch} {jobs:?}");
                        for (mut job, want) in jobs.into_iter().zip(expected) {
                            if let (Some(a), Some(b)) = (job.3, want.3) {
                                assert!((a - b).abs() < 1e-9);
                                job.3 = Some(b);
                            }
                            assert_eq!(job, want);
                        }
                        assert_eq!((out.shelf_n, out.b_n, out.final_n), (4, b, n));
                        assert_eq!(out.attempts, u64::from(strategy != Strategy::B));
                    }
                }
            }
        }

        #[test]
        fn shelf_beats_cells_and_sets_the_target() {
            let mut inst = rectangles();
            inst.l = 40.;
            let opts = Options {
                pitch: false,
                max_k: 2,
                ..options()
            };
            let out = run(&inst, &opts, Instant::now(), |_, job| {
                if job.n_sets != 2 {
                    Err("only pairs available".into())
                } else if job.target_length.is_none() {
                    Ok(upright_pair(20.))
                } else {
                    Ok(rotated(2))
                }
            })
            .unwrap();
            assert_eq!(
                (out.shelf_n, out.b_n, out.final_n, out.attempts),
                (3, 2, 4, 0)
            );
        }

        // Block engines on individual replies. Wait for the first lane to drop its
        // job after sending to batch, so the sibling cannot overtake that result.
        type Reply = mpsc::Sender<Result<StripResult, String>>;
        type Request = (StripJob, Reply);

        fn wait_for(ready: impl Fn() -> bool) {
            let until = Instant::now() + Duration::from_secs(5);
            while !ready() {
                assert!(Instant::now() < until, "lane did not reach expected state");
                thread::yield_now();
            }
        }

        fn request(rx: &mpsc::Receiver<Request>) -> Request {
            rx.recv_timeout(Duration::from_secs(5)).unwrap()
        }

        fn controlled(
            job: &StripJob,
            tx: &Mutex<Option<mpsc::Sender<Request>>>,
        ) -> Result<StripResult, String> {
            let (reply, rx) = mpsc::channel();
            tx.lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .send((job.clone(), reply))
                .unwrap();
            rx.recv_timeout(Duration::from_secs(6)).unwrap()
        }

        fn two_lanes(rx: &mpsc::Receiver<Request>, seed: u64) -> [Request; 2] {
            let mut lanes = [request(rx), request(rx)];
            lanes.sort_by_key(|(job, _)| job.seed);
            let [(a, _), (b, _)] = &lanes;
            assert_eq!((a.seed, b.seed), (seed, seed + 1));
            assert!(Arc::ptr_eq(&a.cancel, &b.cancel));
            assert!(!a.cancel.load(Ordering::Acquire));
            lanes
        }

        #[test]
        fn invalid_result_then_error_leaves_attempt_uncancelled() {
            static TX: Mutex<Option<mpsc::Sender<Request>>> = Mutex::new(None);
            let (tx, rx) = mpsc::channel();
            *TX.lock().unwrap() = Some(tx);
            let (inst, cells, best) = fixture(400., 3);
            let opts = Options {
                threads: 7,
                ..options()
            };
            let search = double_search(&inst, &opts, |_, job| controlled(job, &TX));
            thread::scope(|scope| {
                let handle = scope.spawn(|| search.shrink(&cells, &best));
                let [(slow, second), (fast, first)] = two_lanes(&rx, 1);
                let refs = Arc::strong_count(&fast.cancel);
                first.send(Ok(pair(0., 11.))).unwrap(); // Overlapping rectangles.
                wait_for(|| Arc::strong_count(&fast.cancel) < refs);
                second.send(Err("miss".into())).unwrap();
                handle.join().unwrap().unwrap();
                // Neither reply can legitimately cancel, even after both are received.
                assert!(Arc::ptr_eq(&slow.cancel, &search.attempt.lock().unwrap()));
                assert!(!slow.cancel.load(Ordering::Acquire));
                assert_best(&inst, &best, 3, 152.02);
            });
        }

        #[test]
        fn receive_order_strict_hits_failures_and_tolerance() {
            static TX: Mutex<Option<mpsc::Sender<Request>>> = Mutex::new(None);
            let opts = Options {
                threads: 7,
                ..options()
            };
            for case in [
                "empty",
                "incomplete",
                "invalid",
                "extra-incomplete",
                "wide",
                "over",
                "equal",
                "first",
                "warm",
                "panic",
                "fail",
            ] {
                let (inst, cells, best) = fixture(400., 3);
                let (tx, rx) = mpsc::channel();
                *TX.lock().unwrap() = Some(tx);
                let search = double_search(&inst, &opts, |_, job| controlled(job, &TX));
                thread::scope(|scope| {
                    let handle = scope.spawn(|| search.shrink(&cells, &best));
                    let [(slow, second), (fast, first)] = two_lanes(&rx, 1);
                    assert!(Arc::ptr_eq(&slow.cancel, &search.attempt.lock().unwrap()));
                    let limit = fast.target_length.unwrap() + 1e-9;
                    let refs = Arc::strong_count(&fast.cancel);
                    let mut strip = pair(0., 99.);
                    match case {
                        "empty" => strip.placements.clear(),
                        "incomplete" => strip.placements.truncate(1),
                        "invalid" => strip.placements[1].tx = 1.,
                        "extra-incomplete" => {
                            let mut extra = strip.placements[0].clone();
                            extra.set_id = 2;
                            extra.tx = 40.;
                            strip.placements.push(extra);
                        }
                        "wide" => strip = pair(0., 100.),
                        "over" => strip = pair(0., limit + 1e-10),
                        "equal" => strip = pair(0., limit),
                        _ => {}
                    }
                    match case {
                        "warm" | "fail" => first.send(Err("warm start: rejected".into())).unwrap(),
                        "panic" => drop(first),
                        _ => first.send(Ok(strip)).unwrap(),
                    }
                    wait_for(|| Arc::strong_count(&fast.cancel) < refs);
                    if matches!(case, "first" | "equal") {
                        wait_for(|| slow.cancel.load(Ordering::Acquire));
                    } else {
                        assert!(!slow.cancel.load(Ordering::Acquire), "{case}");
                    }
                    assert!(!handle.is_finished());
                    if case == "fail" {
                        second.send(Err("miss".into())).unwrap();
                    } else {
                        second.send(Ok(pair(0., 98.))).unwrap();
                    }
                    handle.join().unwrap().unwrap();
                    assert!(rx.try_recv().is_err());
                    assert_eq!(slow.cancel.load(Ordering::Acquire), case != "fail");
                    match case {
                        // At tolerance, four copies overshoot the strict border by 4e-9.
                        "fail" | "equal" => assert_best(&inst, &best, 3, 152.02),
                        "first" => assert_best(&inst, &best, 4, 399.03),
                        _ => assert_best(&inst, &best, 4, 395.03),
                    }
                });
            }
        }

        #[test]
        fn cancelled_siblings_drain_before_next_round_and_race() {
            static TX: Mutex<Option<mpsc::Sender<Request>>> = Mutex::new(None);
            let (tx, rx) = mpsc::channel();
            *TX.lock().unwrap() = Some(tx);
            let (inst, cells, best) = fixture(4100., 40);
            let opts = Options {
                strategy: Strategy::Ab,
                threads: 7,
                ..options()
            };
            let search = double_search(&inst, &opts, |_, job| controlled(job, &TX));
            thread::scope(|scope| {
                let handle = scope.spawn(|| {
                    search.shrink(&cells, &best).unwrap();
                    search.race(&best, Solution::default()).unwrap()
                });
                let mut previous = search.cancel.clone();
                for (seed, width) in [(1, 99.), (1001, 96.)] {
                    let [(slow, second), (fast, first)] = two_lanes(&rx, seed);
                    assert!(!Arc::ptr_eq(&previous, &fast.cancel));
                    previous = fast.cancel;
                    first.send(Ok(pair(0., width))).unwrap();
                    wait_for(|| slow.cancel.load(Ordering::Acquire));
                    assert!(rx.recv_timeout(Duration::from_millis(30)).is_err());
                    assert_eq!(search.live_lanes.count(), 1);
                    second.send(Ok(pair(0., 95.))).unwrap();
                }
                // 43 copies of width 96 still fit the 3% admission rule.
                let [(a, first), (_, second)] = two_lanes(&rx, 2001);
                assert!(!Arc::ptr_eq(&previous, &a.cancel));
                first.send(Err("miss".into())).unwrap();
                second.send(Err("miss".into())).unwrap();
                for (job, reply) in two_lanes(&rx, 0) {
                    assert!(!Arc::ptr_eq(&a.cancel, &job.cancel));
                    assert_eq!((job.n_sets, job.target_length), (43, Some(inst.l)));
                    reply.send(Err("done".into())).unwrap();
                }
                assert_eq!(handle.join().unwrap(), 1);
                assert_eq!(search.live_lanes.count(), 0);
                assert_best(&inst, &best, 42, 4073.41);
            });
        }

        #[test]
        fn ab_race_publishes_the_new_best_after_draining_the_winner() {
            static TX: Mutex<Option<mpsc::Sender<Request>>> = Mutex::new(None);
            let (tx, rx) = mpsc::channel();
            *TX.lock().unwrap() = Some(tx);
            let mut inst = rectangles();
            inst.l = 40.;
            let opts = Options {
                strategy: Strategy::Ab,
                pitch: false,
                max_k: 2,
                threads: 7,
                ..options()
            };
            thread::scope(|scope| {
                let handle = scope.spawn(|| {
                    run(&inst, &opts, Instant::now(), |_, job| {
                        if job.target_length.is_some() {
                            controlled(job, &TX)
                        } else if job.n_sets == 2 {
                            Ok(upright_pair(20.))
                        } else {
                            Err("no single".into())
                        }
                    })
                });
                let [(slow, second), (_, first)] = two_lanes(&rx, 1);
                first.send(Ok(rotated(2))).unwrap();
                wait_for(|| slow.cancel.load(Ordering::Acquire));
                assert!(rx.recv_timeout(Duration::from_millis(30)).is_err());
                second.send(Err("cancelled".into())).unwrap();
                for (job, reply) in two_lanes(&rx, 0) {
                    let progress = opts.progress.as_ref().unwrap().lock().unwrap();
                    assert_eq!((progress.phase, progress.best_n), ("race", 4));
                    assert_eq!((job.n_sets, job.target_length), (5, Some(40.)));
                    assert!(!Arc::ptr_eq(&slow.cancel, &job.cancel));
                    reply.send(Err("done".into())).unwrap();
                }
                let out = handle.join().unwrap().unwrap();
                assert_eq!((out.b_n, out.final_n, out.attempts), (2, 4, 1));
                let events: Vec<_> = out.trace.iter().map(|e| (e.phase, e.n)).collect();
                assert_eq!(
                    events,
                    [
                        ("shelf", out.shelf_n),
                        ("cells_end", out.shelf_n),
                        ("shrink", 4),
                        ("shrink_end", 4),
                        ("race_end", 4)
                    ]
                );
                assert_eq!(out.best_ms, out.trace[2].ms);
            });
        }

        #[test]
        fn deadline_and_late_lane_preserve_the_incumbent() {
            static TX: Mutex<Option<mpsc::Sender<Request>>> = Mutex::new(None);
            for late in [false, true] {
                let (tx, rx) = mpsc::channel();
                *TX.lock().unwrap() = Some(tx);
                let (inst, cells, best) = fixture(4100., 40);
                let opts = options();
                let mut search = double_search(&inst, &opts, |_, job| controlled(job, &TX));
                search.stop = Instant::now() + Duration::from_millis(3250);
                search.drain_until = search.stop + Duration::from_millis(500);
                thread::scope(|scope| {
                    let handle = scope.spawn(|| search.shrink(&cells, &best));
                    let (job, reply) = request(&rx);
                    thread::sleep(search.stop.saturating_duration_since(Instant::now()));
                    search.cancel.store(true, Ordering::Release);
                    search
                        .attempt
                        .lock()
                        .unwrap()
                        .store(true, Ordering::Release);
                    assert!(job.cancel.load(Ordering::Acquire));
                    if late {
                        handle.join().unwrap().unwrap();
                        assert_eq!(search.live_lanes.count(), 1);
                        reply.send(Ok(pair(0., 99.))).unwrap();
                        wait_for(|| search.live_lanes.count() == 0);
                    } else {
                        reply.send(Ok(pair(0., 99.))).unwrap();
                        handle.join().unwrap().unwrap();
                    }
                    assert!(rx.try_recv().is_err());
                    assert_best(&inst, &best, 40, 2039.39);
                });
            }
        }
    }

    #[test]
    fn shortest_cell_greedy_loses_one_set() {
        let plan = knapsack(&[(300., 1), (590., 2)], 6001.01, 30);
        assert_eq!(plan, vec![1; 10]);
        assert!(knapsack(&[(300., 1)], 301., 1).is_empty());
    }

    #[test]
    fn experiment_defaults_and_cell_limits() {
        let opts = Options::default();
        assert_eq!((opts.max_k, opts.warm), (4, Warm::Stack));
        for max_k in [0, 9] {
            let opts = Options {
                max_k,
                deadline: 0.,
                ..Default::default()
            };
            assert!(solve(&rectangles(), &opts).unwrap_err().contains("max-k"));
        }
    }

    #[test]
    fn exact_plan_reuses_the_shortest_combination() {
        let cells = [(100., 1), (190., 2), (290., 3)];
        assert_eq!(exact_plan(&cells, 4), Some(vec![1, 1]));
        // Two shorter singles cost more once each cell pays its gap.
        assert_eq!(exact_plan(&[(100., 1), (200.5, 2)], 2), Some(vec![1]));
        assert_eq!(exact_plan(&[(190., 2)], 3), None);
    }

    fn assert_inside(inst: &Instance, poses: &[Placement]) {
        for p in poses {
            let b = bounds(inst, p);
            assert!(p.tx + b.lo[0] >= 0. && p.tx + b.hi[0] <= inst.l);
            assert!(p.ty + b.lo[1] >= 0. && p.ty + b.hi[1] <= inst.w);
        }
    }

    #[test]
    fn squeeze_scales_translations_and_clamps_rotated_edges() {
        let inst = rectangles();
        let mut poses = rotated(2).placements;
        poses[1].tx = 22.;
        poses.push(Placement {
            type_idx: 0,
            set_id: 3,
            theta: 0.,
            tx: 78.,
            ty: 2.,
        });
        // Right edge 88 gives scale 1/2. Both outer pieces need clamping.
        let result = squeeze(&inst, Solution { placements: poses }).unwrap();
        assert_inside(&inst, &result);
        assert_eq!([result[0].tx, result[1].tx, result[2].tx], [5., 11., 34.]);
        assert_eq!(result[0].theta, std::f64::consts::FRAC_PI_2);
        assert_eq!(result[2].ty, 2.);
        let fitting = Solution { placements: result };
        let before = emit(&inst, &fitting);
        let placements = squeeze(&inst, fitting).unwrap();
        assert_eq!(emit(&inst, &Solution { placements }), before);
    }

    #[test]
    fn squeeze_rejects_poses_that_cannot_fit_by_shifting_x() {
        let mut inst = rectangles();
        let mut sol = Solution {
            placements: rotated(1).placements,
        };
        sol.placements[0].ty = 2.;
        assert!(squeeze(&inst, sol.clone()).is_none());
        sol.placements[0].ty = 0.;
        inst.l = 4.;
        assert!(squeeze(&inst, sol).is_none());
    }

    #[test]
    fn race_uses_exact_tiling_or_squeezes_the_stack() {
        static JOBS: Mutex<Vec<u32>> = Mutex::new(Vec::new());
        static WARM: Mutex<Option<Vec<Placement>>> = Mutex::new(None);
        let inst = rectangles();
        for (strategy, max_k, warm) in [
            (Strategy::A, 4, Warm::Tiling),  // cells skipped
            (Strategy::Ab, 1, Warm::Tiling), // no successful cells
            (Strategy::Ab, 2, Warm::Tiling), // only pairs, target seven
            (Strategy::Ab, 5, Warm::Stack),
            (Strategy::Ab, 5, Warm::Squeeze),
            (Strategy::Ab, 5, Warm::Tiling),
        ] {
            let opts = Options {
                strategy,
                max_k,
                warm,
                threads: 1,
                ..Default::default()
            };
            let out = run(&inst, &opts, Instant::now(), |_, job| {
                if job.target_length.is_some() {
                    *WARM.lock().unwrap() = job.warm_start.clone();
                } else {
                    JOBS.lock().unwrap().push(job.n_sets);
                    if matches!(job.n_sets, 2 | 5) {
                        return Ok(rotated(job.n_sets));
                    }
                }
                Err("no candidate".into())
            })
            .unwrap();
            let count = if strategy == Strategy::A { 0 } else { max_k };
            let jobs = std::mem::take(&mut *JOBS.lock().unwrap());
            assert_eq!(jobs, (1..=count as u32).collect::<Vec<_>>());
            let poses = WARM.lock().unwrap().take().unwrap();
            let target = out.final_n + 1;
            assert_eq!(poses.len(), target);
            for (i, p) in poses.iter().enumerate() {
                assert_eq!(p.set_id as usize, i + 1);
            }
            if warm != Warm::Stack {
                assert_inside(&inst, &poses);
            }
            if warm == Warm::Tiling && max_k == 5 {
                // The eight-set plan repeats pairs. Stacking adds a horizontal piece.
                assert_eq!(target, 8);
                assert!(poses.iter().all(|p| p.theta == std::f64::consts::FRAC_PI_2));
            } else {
                let shelf = shelf::solve(&inst);
                let placements =
                    warm_start(&inst, &out.solution, &shelf, out.final_n, target).unwrap();
                let expected = if warm == Warm::Stack {
                    placements
                } else {
                    squeeze(&inst, Solution { placements }).unwrap()
                };
                let render = |placements| emit(&inst, &Solution { placements });
                assert_eq!(render(poses), render(expected));
            }
        }
    }

    #[test]
    fn actual_edges_and_ids_across_offset_cells() {
        let inst = parse_instance(
            r#"{"L":6000,"W":1500,"pieces":[
            {"id":"p","quantity":1,"vertices":[[100,300],[140,300],[140,310],[100,310]]}
        ]}"#,
        )
        .unwrap();
        let cell = |tx| Solution {
            placements: vec![Placement {
                type_idx: 0,
                set_id: 1,
                theta: 0.,
                tx,
                ty: 0.,
            }],
        };
        let sol = tile(&inst, &[cell(25.), cell(-99.)], &[0, 1]);
        let r = validate(&inst, &emit(&inst, &sol), Mode::Strict).unwrap();
        assert_eq!((r.n_valid, r.ne), (2, 0));
        assert!((1.01..1.010001).contains(&r.min_gap));
    }

    #[test]
    fn extra_sets_are_complete_and_within_height() {
        let mut inst = training();
        let shelf = shelf::solve(&inst);
        for target in [26, 28] {
            inst.l = 6000.;
            let placements = warm_start(&inst, &shelf, &shelf, 25, target).unwrap();
            let sol = Solution { placements };
            let (_, right) = extent(&inst, &sol);
            assert!(right > inst.l);
            inst.l = right.ceil();
            let r = validate(&inst, &emit(&inst, &sol), Mode::Strict).unwrap();
            assert_eq!((r.n_valid, r.ne), (target, 0));
        }
    }

    #[test]
    fn lane_budget() {
        let mut opts = Options::default();
        assert_eq!(opts.lanes(), 3);
        opts.threads = 1;
        assert_eq!(opts.lanes(), 1);
    }

    #[test]
    fn watchdog_returns_shelf_even_if_lane_ignores_cancel() {
        static STARTED: AtomicBool = AtomicBool::new(false);
        let opts = Options {
            strategy: Strategy::A,
            deadline: 2.,
            threads: 1,
            ..Default::default()
        };
        let inst = training();
        let start = Instant::now();
        let r = run(&inst, &opts, start, |_, _| {
            STARTED.store(true, Ordering::Release);
            thread::sleep(Duration::from_secs(3));
            panic!("simulated late lane panic")
        })
        .unwrap();
        assert!(STARTED.load(Ordering::Acquire));
        assert!(start.elapsed() < Duration::from_millis(2500));
        assert_eq!(r.final_n, 25);
        assert_eq!(r.live_lanes.count(), 1);
        let returned = Instant::now();
        while r.live_lanes.count() != 0 {
            assert!(returned.elapsed() < Duration::from_secs(2));
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn real_lanes_quiesce_within_two_seconds_of_return() {
        static ACTIVE: AtomicUsize = AtomicUsize::new(0);
        static STARTED: AtomicUsize = AtomicUsize::new(0);
        for strategy in [Strategy::B, Strategy::Ab] {
            let opts = Options {
                strategy,
                deadline: if strategy == Strategy::B { 2.5 } else { 11.5 },
                cell_secs: 2.,
                ..Default::default()
            };
            let inst = read_instance("data/train/set_000020.json").unwrap();
            let start = Instant::now();
            let outcome = run(&inst, &opts, start, |inst, job| {
                STARTED.fetch_add(1, Ordering::SeqCst);
                assert!(ACTIVE.fetch_add(1, Ordering::SeqCst) < 3);
                let r = solve_strip(inst, job);
                ACTIVE.fetch_sub(1, Ordering::SeqCst);
                r
            })
            .unwrap();
            let returned = Instant::now();
            let started = STARTED.swap(0, Ordering::SeqCst);
            if strategy == Strategy::B {
                assert_eq!(started, 3);
            } else {
                assert!(started >= 7 && outcome.attempts > 0);
            }
            let live_at_return = ACTIVE.load(Ordering::SeqCst);
            while ACTIVE.load(Ordering::SeqCst) != 0 {
                assert!(
                    returned.elapsed() < Duration::from_secs(2),
                    "{strategy:?} still active"
                );
                thread::sleep(Duration::from_millis(5));
            }
            eprintln!(
                "{strategy:?}: {started} jobs, returned at {:?}, idle at {:?}",
                returned - start,
                start.elapsed()
            );
            if strategy == Strategy::Ab {
                assert_eq!(live_at_return, 0, "race overlapped the next bench file");
            }
        }
    }
}
