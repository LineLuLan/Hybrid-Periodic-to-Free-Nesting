//! Single fixed-height strip job. Keep the original f64 geometry for scoring
//! and convert only at jagua's external representation boundary.
//! Status: a complete layout can seed the next call. The caller decides fit.
//! Cancellation is cooperative during sparrow's search. Recheck latency on
//! larger jobs since initial construction does not poll the terminator.
use crate::{
    Instance, PieceType, Placement,
    geom::{self, Bounds, rotate},
};
use jagua_rs::{
    entities::Layout,
    io::{
        ext_repr::{
            ExtItem, ExtLayout, ExtOrientation, ExtPlacedItem, ExtRotation, ExtSPolygon, ExtShape,
            ExtTransformation,
        },
        import::Importer,
    },
    probs::spp::entities::{SPProblem, SPSolution},
    probs::spp::io::{
        self as spp,
        ext_repr::{ExtItem as DemandItem, ExtSPInstance, ExtSPSolution},
    },
};
use rand::{SeedableRng, rngs::Xoshiro256PlusPlus};
use sparrow::{
    config::DEFAULT_SPARROW_CONFIG,
    optimizer::{optimize, separator::Separator},
    util::{
        listener::{DummySolListener, ReportType, SolutionListener},
        terminator::Terminator,
    },
};
use std::{
    f64::consts::{PI, TAU},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Clone, Debug)]
pub enum Angles {
    Continuous,
    /// Allowed rotations in degrees, without reflections.
    Discrete(Vec<f64>),
}

#[derive(Clone, Debug)]
pub struct StripJob {
    pub n_sets: u32,
    pub angles: Angles,
    pub explore_secs: f64,
    pub compress_secs: f64,
    pub workers: usize,
    pub seed: u64,
    pub min_sep: f64,
    pub cancel: Arc<AtomicBool>,
    pub warm_start: Option<Vec<Placement>>,
    pub target_length: Option<f64>,
}

impl Default for StripJob {
    fn default() -> Self {
        let config = DEFAULT_SPARROW_CONFIG;
        Self {
            n_sets: 1,
            angles: Angles::Continuous,
            explore_secs: config.expl_cfg.time_limit.as_secs_f64(),
            compress_secs: config.cmpr_cfg.time_limit.as_secs_f64(),
            workers: 2,
            seed: 1,
            min_sep: 1.01,
            cancel: Arc::new(AtomicBool::new(false)),
            warm_start: None,
            target_length: None,
        }
    }
}

#[derive(Debug)]
pub struct StripResult {
    pub length: f64,
    pub placements: Vec<Placement>,
    pub density: f64,
    pub elapsed_secs: f64,
}

// A target hit stops this job only. Siblings keep searching until the
// orchestrator has checked the exported f64 geometry.
struct Target<'a> {
    inst: &'a Instance,
    shift: f64,
    length: Option<f64>,
    hit: &'a AtomicBool,
}

impl SolutionListener for Target<'_> {
    fn report(&mut self, report: ReportType, solution: &SPSolution) {
        // sparrow 6186a79 src/optimizer/explore.rs:30-39 reports the initial
        // snapshot before separating. Check it with jagua src/entities/layout.rs:163.
        // fit_strip also adds relative padding (spp/entities/problem.rs:52-63),
        // so compare the exported right edge, not the padded strip width.
        if let Some(limit) = self.length
            && matches!(report, ReportType::ExplFeas | ReportType::CmprFeas)
            && export_poses(self.inst, solution, self.shift).1 <= limit
            && Layout::from_snapshot(solution.layout_snapshot()).is_collision_free()
        {
            self.hit.store(true, Ordering::Release);
        }
    }
}

struct Stop<'a> {
    cancel: &'a AtomicBool,
    hit: &'a AtomicBool,
    end: Instant,
    phase_end: Instant,
}

impl Terminator for Stop<'_> {
    fn kill(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
            || self.hit.load(Ordering::Acquire)
            || Instant::now() >= self.phase_end
    }

    fn new_timeout(&mut self, timeout: Duration) {
        self.phase_end = Instant::now()
            .checked_add(timeout)
            .unwrap_or(self.end)
            .min(self.end);
    }

    fn timeout_at(&self) -> Option<Instant> {
        Some(self.phase_end)
    }
}

fn polygon(piece: &PieceType) -> ExtSPolygon {
    if let Some(r) = piece.radius {
        // Apothem >= r even after f32 rounding. Reserve half the 0.01 mm
        // radial allowance for rounding and the small outward margin.
        let sides = (PI / (r / (r + 0.005)).acos()).ceil() as usize;
        let outer = r * (1. + f64::from(f32::EPSILON)) / (PI / sides as f64).cos();
        ExtSPolygon(
            (0..sides)
                .map(|i| {
                    let (sin, cos) = (TAU * i as f64 / sides as f64).sin_cos();
                    ((outer * cos) as f32, (outer * sin) as f32)
                })
                .collect(),
        )
    } else {
        ExtSPolygon(
            piece
                .verts
                .iter()
                .map(|&[x, y]| (x as f32, y as f32))
                .collect(),
        )
    }
}

#[test]
fn circle_edges_enclose_the_disk_after_f32_conversion() {
    for r in [1., 45., 749.] {
        let ExtSPolygon(vertices) = polygon(&PieceType {
            id: "circle".into(),
            qty: 1,
            verts: vec![],
            radius: Some(r),
        });
        for (&(x, y), &(a, b)) in vertices.iter().zip(vertices.iter().cycle().skip(1)) {
            let (x, y, a, b) = (f64::from(x), f64::from(y), f64::from(a), f64::from(b));
            assert!(x.hypot(y) - r < 0.01);
            assert!((x * b - y * a) / (a - x).hypot(b - y) >= r);
        }
    }
}

const EDGE: f64 = 0.005;

// jagua-rs 2.0.0 src/io/import.rs:48-54,88 inflates each piece by sep/2.
// src/probs/spp/io/import.rs:54-61 and entities/strip.rs:46-49 deflate the
// strip by sep/2. Extend each side by sep - EDGE and translate the origin
// by the same amount, preserving the full separation between pieces.
fn shift(job: &StripJob) -> f64 {
    job.min_sep - EDGE
}

fn external(inst: &Instance, job: &StripJob) -> ExtSPInstance {
    let rotation = match &job.angles {
        Angles::Continuous => ExtRotation::Continuous {},
        Angles::Discrete(a) => ExtRotation::Discrete {
            angles: a.iter().map(|&x| x as f32).collect(),
        },
    };
    let items = inst
        .types
        .iter()
        .enumerate()
        .map(|(id, t)| DemandItem {
            demand: u64::from(t.qty) * u64::from(job.n_sets),
            base: ExtItem {
                id: id as u64,
                orientation: ExtOrientation {
                    rotation: rotation.clone(),
                    reflection_axes: vec![],
                },
                shape: ExtShape::SimplePolygon(polygon(t)),
                min_quality: None,
            },
        })
        .collect();
    ExtSPInstance {
        name: "hpfn".into(),
        items,
        // Leave two f32 steps for contact rounding at exact fits (one per
        // edge). Restore the physical margin on export in f64.
        strip_height: ((inst.w + 2. * shift(job)) as f32).next_up().next_up(),
        min_item_separation: job.min_sep as f32,
    }
}

fn local_bounds(inst: &Instance, p: &Placement) -> Bounds {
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

fn length(inst: &Instance, placements: &[Placement]) -> f64 {
    placements
        .iter()
        .map(|p| p.tx + local_bounds(inst, p).hi[0])
        .fold(0., f64::max)
}

fn warm_solution(
    inst: &Instance,
    job: &StripJob,
    poses: &[Placement],
) -> Result<ExtSPSolution, String> {
    let mut remaining: Vec<_> = inst
        .types
        .iter()
        .map(|t| u64::from(t.qty) * u64::from(job.n_sets))
        .collect();
    let mut placed_items = Vec::with_capacity(poses.len());
    for p in poses {
        let count = remaining
            .get_mut(p.type_idx)
            .ok_or("unknown warm start type")?;
        *count = count.checked_sub(1).ok_or("excess warm start copies")?;
        if ![p.tx, p.ty, p.theta.to_degrees()]
            .iter()
            .all(|&x| (x as f32).is_finite())
        {
            return Err("invalid warm start pose".into());
        }
        placed_items.push(ExtPlacedItem {
            item_id: p.type_idx as u64,
            transformation: ExtTransformation {
                reflected: false,
                rotation: p.theta.to_degrees() as f32,
                translation: ((p.tx + shift(job)) as f32, (p.ty + shift(job)) as f32),
            },
        });
    }
    if remaining.iter().any(|&n| n != 0) {
        return Err("incomplete warm start".into());
    }
    // From the shifted origin, allow the full inset at the right plus
    // rounding and the circle polygon's outward allowance.
    let width = shift(job) + length(inst, poses) + job.min_sep + 0.01;
    let density = (inst.set_area() * f64::from(job.n_sets) / (inst.w * width)) as f32;
    Ok(ExtSPSolution {
        strip_width: width as f32,
        layout: ExtLayout {
            container_id: 0,
            placed_items,
            density,
        },
        density,
        run_time_sec: 0,
    })
}

fn export_poses(inst: &Instance, solution: &SPSolution, shift: f64) -> (Vec<Placement>, f64) {
    let mut right = 0.0_f64;
    let poses = spp::export(solution, solution.time_stamp)
        .layout
        .placed_items
        .into_iter()
        .map(|item| {
            let t = item.transformation;
            let mut p = Placement {
                type_idx: item.item_id as usize,
                set_id: 0,
                theta: f64::from(t.rotation).to_radians(),
                tx: f64::from(t.translation.0) - shift,
                ty: f64::from(t.translation.1) - shift,
            };
            let b = local_bounds(inst, &p);
            p.tx = p.tx.max(EDGE - b.lo[0]);
            p.ty = p.ty.min(inst.w - EDGE - b.hi[1]).max(EDGE - b.lo[1]);
            right = right.max(p.tx + b.hi[0]);
            p
        })
        .collect();
    (poses, right)
}

// The imported proxy can round neighboring translations apart. Sweep the
// original poses in f64, using the same transforms and distances as output.
fn warm_separated(inst: &Instance, poses: &[Placement], min_sep: f64) -> bool {
    let gap = min_sep - 1e-9;
    let mut shapes = Vec::with_capacity(poses.len());
    for p in poses {
        let t = &inst.types[p.type_idx];
        let center = [p.tx, p.ty];
        let rot = p.theta.sin_cos();
        let vertices: Vec<_> = t
            .verts
            .iter()
            .map(|&v| {
                let [x, y] = rotate(v, rot);
                [x + p.tx, y + p.ty]
            })
            .collect();
        let bounds = match t.radius {
            Some(r) => Bounds {
                lo: [p.tx - r, p.ty - r],
                hi: [p.tx + r, p.ty + r],
            },
            None => Bounds::of(vertices.iter().copied()),
        };
        shapes.push((bounds, center, t.radius, vertices));
    }
    shapes.sort_unstable_by(|a, b| a.0.lo[0].total_cmp(&b.0.lo[0]));
    for (i, (a, c, r, p)) in shapes.iter().enumerate() {
        for (b, d, s, q) in &shapes[i + 1..] {
            if b.lo[0] - a.hi[0] > gap {
                break;
            }
            if a.distance2(*b) > gap * gap {
                continue;
            }
            let distance = match (*r, *s) {
                (Some(r), Some(s)) => geom::circle_distance(*c, r, *d, s),
                (Some(r), None) => geom::circle_polygon_distance(*c, r, q),
                (None, Some(s)) => geom::circle_polygon_distance(*d, s, p),
                (None, None) => geom::polygon_distance(p, q),
            };
            if !distance.is_finite() || distance < gap {
                return false;
            }
        }
    }
    true
}

fn choose_layout(
    inst: &Instance,
    job: &StripJob,
    warm_feasible: bool,
    optimized: (Vec<Placement>, f64),
) -> (Vec<Placement>, f64) {
    // A narrower padded f32 strip need not improve the true f64 right edge.
    if let Some(warm) = &job.warm_start
        && warm_feasible
    {
        let previous = length(inst, warm);
        if previous <= optimized.1 && warm_separated(inst, warm, job.min_sep) {
            return (warm.clone(), previous);
        }
    }
    optimized
}

/// Pack exactly the requested demand. The strip may extend past the sheet.
/// A warm start must be complete, but squeezed seeds can overlap.
pub fn solve_strip(inst: &Instance, job: &StripJob) -> Result<StripResult, String> {
    let start = Instant::now();
    if job.n_sets == 0 || job.workers == 0 {
        return Err("sets and workers must be positive".into());
    }
    if inst
        .types
        .iter()
        .any(|p| p.radius.is_some_and(|r| 2. * (r + EDGE) > inst.w))
    {
        return Err("circle too large for strip".into());
    }
    let mut cfg = DEFAULT_SPARROW_CONFIG;
    let duration =
        |secs| Duration::try_from_secs_f64(secs).map_err(|e| format!("invalid time: {e}"));
    cfg.expl_cfg.time_limit = duration(job.explore_secs)?;
    cfg.cmpr_cfg.time_limit = duration(job.compress_secs)?;
    cfg.expl_cfg.separator_config.n_workers = job.workers;
    cfg.cmpr_cfg.separator_config.n_workers = job.workers;
    if job.target_length.is_some() {
        // Sparrow polls the terminator between strikes. Its default 200
        // non-improving iterations can keep a cancelled race alive for
        // several seconds on a full sheet. Use shorter strikes for races.
        // HPFN_RACE_STRIKE overrides the cap (0 = keep sparrow's default);
        // experiment knob for search quality versus cancel latency.
        let cap = std::env::var("HPFN_RACE_STRIKE")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(8);
        if cap > 0 {
            for sep in [
                &mut cfg.expl_cfg.separator_config,
                &mut cfg.cmpr_cfg.separator_config,
            ] {
                sep.iter_no_imprv_limit = sep.iter_no_imprv_limit.min(cap);
            }
        }
    }
    let end = start
        .checked_add(cfg.expl_cfg.time_limit)
        .and_then(|t| t.checked_add(cfg.cmpr_cfg.time_limit))
        .ok_or("deadline out of range")?;
    let hit = AtomicBool::new(false);
    let mut stop = Stop {
        cancel: &job.cancel,
        hit: &hit,
        end,
        phase_end: end,
    };

    let importer = Importer::new(
        cfg.cde_config,
        cfg.poly_simpl_tolerance,
        cfg.narrow_concavity_cutoff_ratio,
    );
    let instance = spp::import_instance(&importer, &external(inst, job))
        .map_err(|e| format!("strip input: {e}"))?;
    let mut initial = job
        .warm_start
        .as_deref()
        .map(|poses| {
            let ext = warm_solution(inst, job, poses).map_err(|e| format!("warm start: {e}"))?;
            spp::import_solution(&instance, &ext).map_err(|e| format!("warm start: {e}"))
        })
        .transpose()?;
    // solve.rs::squeeze scales translations without checking pair distances.
    // explore.rs:30-48 retains the seed unless the strip gets *narrower*,
    // losing a successful separation at the original width. Separate such
    // seeds first so even a zero-improvement optimization has a safe baseline.
    let warm_feasible = initial
        .as_ref()
        .is_some_and(|seed| Layout::from_snapshot(seed.layout_snapshot()).is_collision_free());
    if let Some(seed) = &initial
        && !warm_feasible
    {
        let mut prob = SPProblem::new(instance.clone()).map_err(|e| format!("warm start: {e}"))?;
        prob.restore(seed);
        let mut separator = Separator::new(
            prob,
            Xoshiro256PlusPlus::seed_from_u64(job.seed),
            cfg.expl_cfg.separator_config,
        );
        let (separated, tracker) = separator.separate(&stop, &mut DummySolListener);
        initial = if tracker.get_total_loss() == 0. {
            Some(separated)
        } else if stop.kill() {
            return Err("warm start: separation stopped before feasibility".into());
        } else {
            // A squeezed width can be impossible. Let sparrow construct a
            // cold layout with room to grow instead of retaining collisions.
            None
        };
    }
    let solution = optimize(
        instance,
        Xoshiro256PlusPlus::seed_from_u64(job.seed),
        &mut Target {
            inst,
            shift: shift(job),
            length: job.target_length,
            hit: &hit,
        },
        &mut stop,
        &cfg.expl_cfg,
        &cfg.cmpr_cfg,
        initial.as_ref(),
    )
    .map_err(|e| format!("strip optimization: {e}"))?;
    let optimized = export_poses(inst, &solution, shift(job));
    let (mut placements, right) = choose_layout(inst, job, warm_feasible, optimized);
    let mut counts = vec![0u64; inst.types.len()];
    for p in &mut placements {
        let count = &mut counts[p.type_idx];
        p.set_id = (*count % u64::from(job.n_sets)) as u32 + 1;
        *count += 1;
    }
    if inst
        .types
        .iter()
        .zip(counts)
        .any(|(t, n)| n != u64::from(t.qty) * u64::from(job.n_sets))
    {
        return Err("incomplete strip solution".into());
    }
    Ok(StripResult {
        length: right,
        density: inst.set_area() * f64::from(job.n_sets) / (inst.w * right),
        placements,
        elapsed_secs: start.elapsed().as_secs_f64(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Solution,
        io::{emit, read_instance},
        validate::{Mode, validate},
    };

    fn sheet(radius: Option<f64>) -> Instance {
        let a = 1499.99;
        Instance {
            l: 6000.,
            w: 1500.,
            gap: 1.,
            types: vec![PieceType {
                id: "p".into(),
                qty: 1,
                radius,
                verts: if radius.is_some() {
                    vec![]
                } else {
                    vec![[0., 0.], [a, 0.], [a, a], [0., a]]
                },
            }],
        }
    }

    fn check_strip(inst: &Instance, job: &StripJob) -> StripResult {
        let result = solve_strip(inst, job).unwrap();
        let sol = Solution {
            placements: result.placements.clone(),
        };
        let report = validate(inst, &emit(inst, &sol), Mode::Strict).unwrap();
        eprintln!(
            "length={} ms={:.1} {report:?}",
            result.length,
            result.elapsed_secs * 1000.
        );
        assert_eq!(report.ne, 0);
        assert_eq!(report.n_valid, job.n_sets as usize);
        result
    }

    fn short_job(n_sets: u32) -> StripJob {
        StripJob {
            n_sets,
            explore_secs: 2.,
            compress_secs: 0.,
            target_length: Some(6000.),
            ..Default::default()
        }
    }

    #[test]
    fn nearly_full_height_squares() {
        let inst = sheet(None);
        for p in check_strip(&inst, &short_job(3)).placements {
            let b = local_bounds(&inst, &p);
            assert!((p.ty + b.lo[1] - EDGE).abs() < 1e-9);
            assert!((inst.w - p.ty - b.hi[1] - EDGE).abs() < 1e-9);
        }
    }

    #[test]
    fn nearly_full_height_circles() {
        check_strip(&sheet(Some(749.99)), &short_job(3));
    }

    #[test]
    fn training_cell_reaches_horizontal_edge() {
        let inst = read_instance("data/train/set_000000.json").unwrap();
        let cell = check_strip(
            &inst,
            &StripJob {
                seed: 0,
                ..short_job(1)
            },
        );
        let mut margin = f64::INFINITY;
        for p in cell.placements {
            for &v in &inst.types[p.type_idx].verts {
                let y = p.ty + rotate(v, p.theta.sin_cos())[1];
                margin = margin.min(y).min(inst.w - y);
            }
        }
        eprintln!("horizontal margin={margin}");
        assert!((EDGE - 1e-9..=0.02).contains(&margin));
    }

    fn overlapping_pair() -> Vec<Placement> {
        [50., 51.]
            .into_iter()
            .map(|ty| Placement {
                type_idx: 0,
                set_id: 1,
                tx: 10. + EDGE,
                ty,
                theta: 0.,
            })
            .collect()
    }

    fn import_seed(inst: &Instance, job: &StripJob, poses: &[Placement]) -> SPSolution {
        let cfg = DEFAULT_SPARROW_CONFIG;
        let importer = Importer::new(
            cfg.cde_config,
            cfg.poly_simpl_tolerance,
            cfg.narrow_concavity_cutoff_ratio,
        );
        let instance = spp::import_instance(&importer, &external(inst, job)).unwrap();
        spp::import_solution(&instance, &warm_solution(inst, job, poses).unwrap()).unwrap()
    }

    #[test]
    fn proxy_rounding_cannot_restore_overlapping_disks() {
        let inst = sheet(Some(10.));
        let mut job = short_job(2);
        let mut poses = overlapping_pair();
        // At 2^26 an f32 step is 8. The shifted centers round from +3 and
        // +22.9 to +0 and +24, hiding 0.1 mm of actual disk overlap.
        poses[0].tx = 67_108_867. - shift(&job);
        poses[1].tx = poses[0].tx + 19.9;
        poses[1].ty = poses[0].ty;
        let items = warm_solution(&inst, &job, &poses)
            .unwrap()
            .layout
            .placed_items;
        let x = |i: usize| items[i].transformation.translation.0;
        assert_eq!(x(1) - x(0), 24.);
        let mut optimized = poses.clone();
        optimized[1].tx = optimized[0].tx + 24.;
        let right = length(&inst, &optimized);
        job.warm_start = Some(poses);
        let (chosen, edge) = choose_layout(&inst, &job, true, (optimized, right));
        assert_eq!(edge, right);
        assert_eq!(chosen[1].tx - chosen[0].tx, 24.);
    }

    #[test]
    fn restore_checks_rotated_polygons_and_mixed_pairs_at_the_job_gap() {
        let mut inst = sheet(None);
        inst.types[0].verts = vec![[0., 0.], [10., 0.], [10., 2.], [0., 2.]];
        inst.types.push(sheet(Some(1.)).types.remove(0));
        let mut job = short_job(2);
        job.min_sep = 1.25;
        for (kind, offset) in [(0, 2.), (1, 1.)] {
            let mut poses = overlapping_pair();
            poses[0].theta = PI / 2.;
            poses[1].theta = PI / 2.;
            poses[1].type_idx = kind;
            // Rotating the first rectangle puts its right edge at tx.
            for (gap, restore) in [(1.20, false), (1.25, true)] {
                poses[1].tx = poses[0].tx + offset + gap;
                let previous = length(&inst, &poses);
                let mut optimized = poses.clone();
                optimized[1].tx += 2.;
                job.warm_start = Some(poses.clone());
                let (_, edge) = choose_layout(&inst, &job, true, (optimized, previous + 2.));
                assert_eq!(edge, if restore { previous } else { previous + 2. });
            }
        }
    }

    #[test]
    fn overlapping_seed_under_target_is_not_a_hit_or_a_fallback() {
        let inst = sheet(Some(10.));
        let mut job = short_job(2);
        let poses = overlapping_pair();
        let seed = import_seed(&inst, &job, &poses);
        let hit = AtomicBool::new(false);
        let mut listener = Target {
            inst: &inst,
            shift: shift(&job),
            length: job.target_length,
            hit: &hit,
        };
        listener.report(ReportType::ExplFeas, &seed);
        assert!(!hit.load(Ordering::Acquire));
        let old_right = length(&inst, &poses);
        job.warm_start = Some(poses);
        let result = check_strip(&inst, &job);
        assert!(result.length >= old_right);
    }

    #[test]
    fn real_right_edge_controls_target_even_when_strip_is_wider() {
        let inst = sheet(Some(10.));
        let mut job = short_job(1);
        let poses = vec![Placement {
            type_idx: 0,
            set_id: 1,
            tx: inst.l - 10.,
            ty: 11.,
            theta: 0.,
        }];
        let seed = import_seed(&inst, &job, &poses);
        assert!(f64::from(seed.strip_width()) > inst.l);
        let hit = AtomicBool::new(false);
        let mut listener = Target {
            inst: &inst,
            shift: shift(&job),
            length: Some(inst.l - 0.01),
            hit: &hit,
        };
        listener.report(ReportType::ExplFeas, &seed);
        assert!(!hit.load(Ordering::Acquire));
        listener.length = Some(inst.l);
        listener.report(ReportType::ExplFeas, &seed);
        assert!(hit.load(Ordering::Acquire));
        job.warm_start = Some(poses);
        let result = check_strip(&inst, &job);
        assert!((result.length - inst.l).abs() < 0.001);
        assert!((result.placements[0].ty - 11.).abs() < 0.001);
    }

    #[test]
    fn impossible_seed_width_can_grow_on_cold_construction() {
        let mut inst = sheet(Some(10.));
        inst.w = 22.;
        let mut job = short_job(2);
        let mut poses = overlapping_pair();
        for p in &mut poses {
            p.ty = 11.;
        }
        job.warm_start = Some(poses);
        assert!(check_strip(&inst, &job).length > 40.);
    }

    #[test]
    fn cancelled_separation_cannot_return_imported_overlap() {
        let mut job = short_job(2);
        job.warm_start = Some(overlapping_pair());
        job.cancel.store(true, Ordering::Release);
        let err = solve_strip(&sheet(Some(10.)), &job).unwrap_err();
        assert!(err.starts_with("warm start:"), "{err}");
    }
}
