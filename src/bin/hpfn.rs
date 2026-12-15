use clap::{Parser, Subcommand, ValueEnum};
use hpfn::{
    Instance, Solution,
    engine::{Angles, StripJob, solve_strip},
    geom::Point,
    io::{emit, read_instance},
    shelf,
    solve::{LiveLanes, Options, format_trace, solve_from},
    validate::{Mode, Report, repair, validate},
};
use serde::Deserialize;
use sparrow::consts::{DEFAULT_COMPRESS_TIME_RATIO, DEFAULT_EXPLORE_TIME_RATIO};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{ErrorKind, Write},
    num::NonZeroUsize,
    path::{Path, PathBuf},
    process::{self, ExitCode},
    thread,
    time::{Duration, Instant},
};

#[derive(Parser)]
struct Cli {
    #[command(subcommand)]
    action: Action,
}

#[derive(Subcommand)]
enum Action {
    Strip {
        input: PathBuf,
        #[arg(long)]
        sets: u32,
        #[arg(long)]
        secs: f64,
        #[arg(long, default_value_t = StripJob::default().workers)]
        workers: usize,
        #[arg(long, default_value_t = StripJob::default().seed)]
        seed: u64,
        #[arg(long, default_value = "continuous", value_parser = parse_angles)]
        angles: Angles,
        #[arg(short)]
        output: PathBuf,
    },
    Solve {
        input: PathBuf,
        #[arg(short)]
        output: PathBuf,
        #[command(flatten)]
        options: Options,
    },
    Bench {
        dir: PathBuf,
        #[arg(long, default_value = "20")]
        step: NonZeroUsize,
        #[arg(long)]
        limit: Option<usize>,
        #[arg(long)]
        csv: PathBuf,
        /// Save each layout as a contest JSON file in this directory.
        #[arg(long)]
        out_dir: Option<PathBuf>,
        /// Reuse saved layouts that pass strict validation.
        #[arg(long, requires = "out_dir")]
        resume: bool,
        #[command(flatten)]
        options: Options,
    },
    Validate {
        input: PathBuf,
        output: PathBuf,
        #[arg(long, value_enum, default_value = "checker")]
        mode: Mode,
        #[arg(long)]
        json: bool,
    },
    /// Render a contest layout as an SVG image.
    Svg {
        input: PathBuf,
        output: PathBuf,
        #[arg(short = 'o', value_name = "FILE")]
        svg: PathBuf,
    },
    Batch {
        dir: PathBuf,
        #[arg(short)]
        output: PathBuf,
        #[arg(long)]
        csv: PathBuf,
    },
}

fn parse_angles(value: &str) -> Result<Angles, String> {
    if value == "continuous" {
        return Ok(Angles::Continuous);
    }
    value
        .split(',')
        .map(|s| {
            s.trim()
                .parse::<f64>()
                .ok()
                .filter(|a| a.is_finite())
                .ok_or_else(|| format!("invalid angle: {s}"))
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Angles::Discrete)
}

fn print_report(r: &Report) {
    println!(
        "N = {}, Nf = {}, Ne = {}, WA = {:.10}, min_gap = {:.10}",
        r.n_total, r.n_valid, r.ne, r.wa, r.min_gap
    );
    for (id, reasons) in &r.violations {
        println!("set {id}: {reasons:?}");
    }
}

fn checked_output(inst: &Instance, sol: Solution) -> Result<(String, Report), String> {
    let mut text = emit(inst, &sol);
    let mut strict = validate(inst, &text, Mode::Strict)?;
    if strict.ne != 0 {
        let fixed = repair(inst, &sol, Mode::Strict)?;
        text = emit(inst, &fixed);
        strict = validate(inst, &text, Mode::Strict)?;
    }
    if strict.ne != 0 {
        return Err(format!("strict validation failed: {:?}", strict.violations));
    }
    Ok((text, strict))
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

fn write_bench_output(path: &Path, text: &str) -> Result<(), String> {
    let mut suffix = 0;
    let (temp, mut file) = loop {
        let temp = path.with_file_name(format!(".hpfn-{}-{suffix}.tmp", process::id()));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
        {
            Ok(file) => break (temp, file),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => suffix += 1,
            Err(e) => return Err(format!("{}: {e}", temp.display())),
        }
    };
    // Publish only after the complete layout is synced and the handle is closed.
    let written = file
        .write_all(text.as_bytes())
        .and_then(|()| file.sync_all());
    drop(file);
    let result = written.and_then(|()| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result.map_err(|e| format!("{}: {e}", path.display()))
}

fn resume_output(inst: &Instance, path: &Path) -> Option<(usize, usize)> {
    let text = fs::read_to_string(path).ok()?;
    let strict = validate(inst, &text, Mode::Strict).ok()?;
    if strict.ne != 0 {
        return None;
    }
    let checker = validate(inst, &text, Mode::Checker).ok()?;
    Some((strict.n_valid, checker.ne))
}

#[derive(Deserialize)]
struct SvgLayout {
    placements: Vec<SvgPlacement>,
}

#[derive(Deserialize)]
struct SvgPlacement {
    set_id: u32,
    piece_id: String,
    vertices: Option<Vec<Point>>,
    center: Option<Point>,
}

fn render_svg(inst: &Instance, layout: &str, name: &str) -> Result<String, String> {
    use std::fmt::Write as _;

    let layout: SvgLayout = serde_json::from_str(layout).map_err(|e| e.to_string())?;
    let radii: HashMap<_, _> = inst
        .types
        .iter()
        .map(|p| (p.id.as_str(), p.radius))
        .collect();
    let (l, w) = (inst.l, inst.w);
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {l} {w}\">\n\
         <rect x=\"0\" y=\"0\" width=\"{l}\" height=\"{w}\" fill=\"white\" stroke=\"#263238\" stroke-width=\"2\" vector-effect=\"non-scaling-stroke\"/>\n\
         <g transform=\"translate(0 {w}) scale(1 -1)\">\n"
    );
    let mut sets = HashSet::new();
    for SvgPlacement {
        set_id,
        piece_id,
        vertices,
        center,
    } in layout.placements
    {
        let radius = radii
            .get(piece_id.as_str())
            .ok_or_else(|| format!("set {set_id}: unknown piece id {piece_id:?}"))?;
        match (radius, vertices, center) {
            (Some(r), None, Some([x, y])) => {
                let _ = write!(svg, "<circle cx=\"{x}\" cy=\"{y}\" r=\"{r}\"");
            }
            (None, Some(vertices), None) if vertices.len() >= 3 => {
                svg.push_str("<polygon points=\"");
                for (i, [x, y]) in vertices.into_iter().enumerate() {
                    if i > 0 {
                        svg.push(' ');
                    }
                    let _ = write!(svg, "{x},{y}");
                }
                svg.push('"');
            }
            _ => {
                return Err(format!(
                    "set {set_id}: invalid geometry for piece {piece_id:?}"
                ));
            }
        }

        sets.insert(set_id);
        // Match the web layout palette keyed by set ID.
        let hue = (f64::from(set_id) * 137.508 + 30.) % 360.;
        let _ = writeln!(
            svg,
            " fill=\"hsl({hue:.3} 58% 67%)\" stroke=\"hsl({hue:.3} 60% 31%)\" stroke-width=\"0.65\" vector-effect=\"non-scaling-stroke\"/>"
        );
    }
    let name = name
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let n = sets.len();
    let density = 100. * n as f64 * inst.set_area() / (l * w);
    let font_size = w * 0.035;
    let _ = writeln!(
        svg,
        "</g>\n<text x=\"{}\" y=\"{}\" font-family=\"sans-serif\" font-size=\"{font_size}\" fill=\"#263238\" stroke=\"white\" stroke-width=\"{}\" paint-order=\"stroke\">{name} | {n} sets | density {density:.2}%</text>\n</svg>",
        font_size * 0.5,
        font_size * 1.2,
        font_size * 0.1,
    );
    Ok(svg)
}

fn inputs(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut paths = Vec::new();
    for entry in fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let path = entry.map_err(|e| format!("{}: {e}", dir.display()))?.path();
        if path.extension().is_some_and(|ext| ext == "json") && path.is_file() {
            paths.push(path);
        }
    }
    paths.sort();
    Ok(paths)
}

fn csv_name(name: &str) -> String {
    if name.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", name.replace('"', "\"\""))
    } else {
        name.to_owned()
    }
}

fn batch(dir: &Path, outdir: &Path, csv: &Path) -> Result<(), String> {
    let paths = inputs(dir)?;
    let mut rows = String::from("file,n_max,n,density,ms,valid_checker,valid_strict,min_gap\n");
    for path in paths {
        let name = path
            .file_name()
            .and_then(|v| v.to_str())
            .ok_or_else(|| format!("invalid filename: {}", path.display()))?;
        let inst = read_instance(&path)?;
        let start = Instant::now();
        let (text, strict) =
            checked_output(&inst, shelf::solve(&inst)).map_err(|e| format!("{name}: {e}"))?;
        let checker = validate(&inst, &text, Mode::Checker).map_err(|e| format!("{name}: {e}"))?;
        let ms = start.elapsed().as_secs_f64() * 1000.;
        if checker.ne != 0 {
            return Err(format!("{name}: checker rejected {} sets", checker.ne));
        }
        write(&outdir.join(name), &text)?;
        let n = strict.n_valid;
        let density = n as f64 * inst.set_area() / (inst.l * inst.w);
        let field = csv_name(name);
        let row = format!(
            "{field},{},{n},{density:.10},{ms:.10},{},{},{:.10}",
            inst.n_max(),
            checker.ne == 0,
            strict.ne == 0,
            strict.min_gap
        );
        println!("{row}");
        rows.push_str(&row);
        rows.push('\n');
    }
    write(csv, &rows)
}

fn wait_for_lanes(pending: &mut Vec<LiveLanes>) {
    const TIMEOUT: Duration = Duration::from_secs(10);
    let live = || pending.iter().map(LiveLanes::count).sum::<usize>();
    let initial = live();
    if initial == 0 {
        pending.clear();
        return;
    }
    let start = Instant::now();
    let mut remaining = initial;
    while remaining > 0 && start.elapsed() < TIMEOUT {
        let left = TIMEOUT.saturating_sub(start.elapsed());
        thread::sleep(left.min(Duration::from_millis(5)));
        remaining = live();
    }
    eprintln!(
        "hpfn: waited {} ms for {initial} draining lane(s)",
        start.elapsed().as_millis()
    );
    if remaining > 0 {
        eprintln!(
            "hpfn: warning: {remaining} lane(s) still draining after {TIMEOUT:?}, continuing"
        );
    }
    // A timed-out lane can still compete with later files.
    pending.retain(|lanes| lanes.count() > 0);
}

fn bench(
    dir: &Path,
    step: NonZeroUsize,
    limit: Option<usize>,
    csv: &Path,
    out_dir: Option<&Path>,
    resume: bool,
    opts: &Options,
) -> Result<(), String> {
    let paths = inputs(dir)?;
    if let Some(out_dir) = out_dir {
        fs::create_dir_all(out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;
    }
    let csv_error = |e| format!("{}: {e}", csv.display());
    write(
        csv,
        "file,n_max,shelf_n,b_n,final_n,ms,ne_checker,strategy,attempts,best_ms,trace\n",
    )?;
    let mut file = fs::OpenOptions::new()
        .append(true)
        .open(csv)
        .map_err(csv_error)?;
    let strategy = opts.strategy.to_possible_value().unwrap();
    let mut pending = Vec::new();
    let (mut total, mut upper, mut ratios, mut count, mut max_ms) = (0, 0, 0., 0usize, 0);
    for path in paths
        .into_iter()
        .step_by(step.get())
        .take(limit.unwrap_or(usize::MAX))
    {
        wait_for_lanes(&mut pending);
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| format!("invalid filename: {}", path.display()))?;
        let start = Instant::now();
        let inst = read_instance(&path)?;
        let output = out_dir.map(|dir| dir.join(name));
        let existing = output
            .as_deref()
            .filter(|_| resume)
            .and_then(|path| resume_output(&inst, path));
        let (shelf_n, b_n, n, ms, ne_checker, row_strategy, attempts, best_ms, trace) =
            if let Some((n, ne_checker)) = existing {
                (0, 0, n, 0, ne_checker, "resumed", 0, 0, "resumed".into())
            } else {
                let result = solve_from(&inst, opts, start).map_err(|e| format!("{name}: {e}"))?;
                pending.push(result.live_lanes);
                let text = emit(&inst, &result.solution);
                let checker = validate(&inst, &text, Mode::Checker)?;
                let ms = start.elapsed().as_millis();
                if let Some(output) = output {
                    write_bench_output(&output, &text)?;
                }
                (
                    result.shelf_n,
                    result.b_n,
                    result.final_n,
                    ms,
                    checker.ne,
                    strategy.get_name(),
                    result.attempts,
                    result.best_ms,
                    format_trace(&result.trace),
                )
            };
        let n_max = inst.n_max();
        writeln!(
            file,
            "{},{n_max},{shelf_n},{b_n},{n},{ms},{ne_checker},{row_strategy},{attempts},{best_ms},{trace}",
            csv_name(name),
        )
        .map_err(csv_error)?;
        total += n;
        upper += n_max;
        max_ms = max_ms.max(ms);
        if n_max > 0 {
            ratios += n as f64 / n_max as f64;
            count += 1;
        }
    }
    println!(
        "sum_n_max={upper} sum_final_n={total} mean_final_n/n_max={:.6} max_ms={max_ms}",
        ratios / count.max(1) as f64
    );
    Ok(())
}

fn run(action: Action, start: Instant) -> Result<bool, String> {
    match action {
        Action::Strip {
            input,
            sets,
            secs,
            workers,
            seed,
            angles,
            output,
        } => {
            let inst = read_instance(input)?;
            let job = StripJob {
                n_sets: sets,
                angles,
                explore_secs: secs * f64::from(DEFAULT_EXPLORE_TIME_RATIO),
                compress_secs: secs * f64::from(DEFAULT_COMPRESS_TIME_RATIO),
                workers,
                seed,
                ..Default::default()
            };
            let result = solve_strip(&inst, &job)?;
            let fits = result.length <= inst.l;
            println!(
                "n={sets} length={:.6} density={:.6} elapsed={:.3} fits={fits}",
                result.length, result.density, result.elapsed_secs
            );
            if fits {
                let (text, report) = checked_output(
                    &inst,
                    Solution {
                        placements: result.placements,
                    },
                )?;
                write(&output, &text)?;
                print_report(&report);
            }
        }
        Action::Solve {
            input,
            output,
            options,
        } => {
            let inst = read_instance(input)?;
            let result = solve_from(&inst, &options, start)?;
            write(&output, &emit(&inst, &result.solution))?;
            println!(
                "n={} shelf_n={} b_n={} attempts={} ms={} best_ms={}",
                result.final_n,
                result.shelf_n,
                result.b_n,
                result.attempts,
                start.elapsed().as_millis(),
                result.best_ms
            );
        }
        Action::Bench {
            dir,
            step,
            limit,
            csv,
            out_dir,
            resume,
            options,
        } => bench(
            &dir,
            step,
            limit,
            &csv,
            out_dir.as_deref(),
            resume,
            &options,
        )?,
        Action::Validate {
            input,
            output,
            mode,
            json,
        } => {
            let inst = read_instance(input)?;
            let text =
                fs::read_to_string(&output).map_err(|e| format!("{}: {e}", output.display()))?;
            let r =
                validate(&inst, &text, mode).map_err(|e| format!("{}: {e}", output.display()))?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string(&r).map_err(|e| format!("report: {e}"))?
                );
            } else {
                print_report(&r);
            }
            return Ok(r.ne == 0);
        }
        Action::Svg { input, output, svg } => {
            let inst = read_instance(&input)?;
            let name = input
                .file_name()
                .and_then(|v| v.to_str())
                .ok_or_else(|| format!("invalid filename: {}", input.display()))?;
            let layout =
                fs::read_to_string(&output).map_err(|e| format!("{}: {e}", output.display()))?;
            let image = render_svg(&inst, &layout, name)
                .map_err(|e| format!("{}: {e}", output.display()))?;
            write(&svg, &image)?;
        }
        Action::Batch { dir, output, csv } => batch(&dir, &output, &csv)?,
    }
    Ok(true)
}

fn main() -> ExitCode {
    let start = Instant::now();
    match run(Cli::parse().action, start) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("hpfn: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::render_svg;
    use hpfn::io::parse_instance;

    #[test]
    fn svg_renders_submitted_geometry_and_counts_distinct_sets() {
        let inst = parse_instance(
            r#"{"L":40,"W":20,"pieces":[{"id":"round","quantity":2,"radius":2},
                {"id":"triangle","quantity":1,"vertices":[[0,0],[4,0],[0,4]]}]}"#,
        )
        .unwrap();
        let svg = render_svg(
            &inst,
            r#"{"placements":[{"set_id":3,"piece_id":"round","center":[7,11]},
                {"set_id":3,"piece_id":"round","center":[12,11]},
                {"set_id":3,"piece_id":"triangle","vertices":[[3,4],[7,4],[3,8]]},
                {"set_id":8,"piece_id":"round","center":[9,3]},
                {"set_id":8,"piece_id":"round","center":[18,3]},
                {"set_id":8,"piece_id":"triangle","vertices":[[23,4],[27,4],[23,8]]}]}"#,
            "A&B<layout>.json",
        )
        .unwrap();

        assert!(svg.contains("viewBox=\"0 0 40 20\""));
        assert!(svg.contains("translate(0 20) scale(1 -1)"));
        assert!(svg.contains("<rect x=\"0\" y=\"0\" width=\"40\" height=\"20\""));
        assert!(svg.contains("<circle cx=\"7\" cy=\"11\" r=\"2\""));
        assert!(svg.contains("<polygon points=\"3,4 7,4 3,8\""));
        assert_eq!(svg.matches("fill=\"hsl(82.524 58% 67%)\"").count(), 3);
        assert_eq!(svg.matches("fill=\"hsl(50.064 58% 67%)\"").count(), 3);
        assert!(svg.contains("A&amp;B&lt;layout&gt;.json | 2 sets | density 8.28%"));
    }

    #[test]
    fn svg_reports_unknown_piece_ids() {
        let inst =
            parse_instance(r#"{"L":40,"W":20,"pieces":[{"id":"p","quantity":1,"radius":2}]}"#)
                .unwrap();
        let error = render_svg(
            &inst,
            r#"{"placements":[{"set_id":1,"piece_id":"unknown","center":[7,11]}]}"#,
            "layout.json",
        )
        .unwrap_err();

        assert!(error.contains("unknown piece id"));
    }
}
