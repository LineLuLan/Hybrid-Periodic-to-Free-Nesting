//! Jobs publish a complete result only after checking the exact download bytes.
//! The solver owns cancellation. Keep measuring its I/O reserve under contention.
use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, FromRequest, Path, Request, State, rejection::StringRejection},
    http::{StatusCode, header},
    response::IntoResponse,
    routing::{get, post},
};
use clap::Parser;
use hpfn::{
    io::{emit, parse_instance},
    solve::{Options, Progress, solve_from},
    validate::{Mode, Report, validate},
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    env, fs,
    net::SocketAddr,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};
use tokio::{net::TcpListener, task, time};
use tower_http::services::ServeDir;

#[derive(Parser)]
struct Cli {
    #[arg(long, default_value = "127.0.0.1:8080")]
    bind: SocketAddr,
}

struct Output {
    text: Bytes,
    report: Value,
}

struct Finished {
    elapsed_ms: u128,
    result: Result<Output, String>,
}

struct Job {
    start: Instant,
    progress: Arc<Mutex<Progress>>,
    n_max: OnceLock<usize>,
    finished: OnceLock<Finished>,
}

type Jobs = Arc<Mutex<HashMap<String, Arc<Job>>>>;

fn metrics(r: &Report) -> Value {
    json!({"Nf": r.n_valid, "Ne": r.ne, "WA": r.wa, "min_gap": r.min_gap})
}

impl Job {
    fn run(&self, id: &str, input: String, threads: usize) -> Result<Output, String> {
        let inst = parse_instance(&input)?;
        self.n_max.set(inst.n_max()).unwrap();
        let mut opts = Options {
            threads,
            progress: Some(self.progress.clone()),
            ..Default::default()
        };
        if let Ok(value) = env::var("HPFN_DEADLINE_SECS") {
            opts.deadline = value.parse().map_err(|_| "invalid HPFN_DEADLINE_SECS")?;
        }
        let outcome = solve_from(&inst, &opts, self.start)?;
        let text = emit(&inst, &outcome.solution);
        let strict = validate(&inst, &text, Mode::Strict)?;
        let checker = validate(&inst, &text, Mode::Checker)?;
        if env::var("HPFN_KEEP").as_deref() == Ok("1") {
            let dir = std::path::Path::new("results/server").join(id);
            fs::create_dir_all(&dir)
                .and_then(|_| fs::write(dir.join("input.json"), input))
                .and_then(|_| fs::write(dir.join("placements.json"), &text))
                .map_err(|e| format!("HPFN_KEEP: {e}"))?;
        }
        Ok(Output {
            text: text.into(),
            report: json!({"strict": metrics(&strict), "checker": metrics(&checker)}),
        })
    }

    fn output(&self) -> Result<&Output, StatusCode> {
        self.finished
            .get()
            .and_then(|f| f.result.as_ref().ok())
            .ok_or(StatusCode::CONFLICT)
    }
}

fn thread_budget(running: usize) -> usize {
    (Options::default().threads / (running + 1)).max(2)
}

async fn submit(
    State(jobs): State<Jobs>,
    request: Request,
) -> Result<Json<Value>, StringRejection> {
    let start = Instant::now();
    // Read raw text so curl --data-binary works with its default content type.
    let input = String::from_request(request, &()).await?;
    let id = format!("{:032x}", rand::random::<u128>());
    let job = Arc::new(Job {
        start,
        progress: Arc::new(Mutex::new(Progress {
            phase: "parse",
            best_n: 0,
        })),
        n_max: OnceLock::new(),
        finished: OnceLock::new(),
    });
    // Take the count and reserve a slot in a single critical section.
    let threads = {
        let mut jobs = jobs.lock().unwrap();
        let running = jobs.values().filter(|j| j.finished.get().is_none()).count();
        jobs.insert(id.clone(), job.clone());
        thread_budget(running)
    };
    let response = Json(json!({"id": id}));
    tokio::spawn(async move {
        let worker = job.clone();
        let key = id.clone();
        let result = task::spawn_blocking(move || worker.run(&key, input, threads))
            .await
            .unwrap_or_else(|_| Err("solver thread failed".into()));
        job.finished.get_or_init(|| Finished {
            elapsed_ms: start.elapsed().as_millis(),
            result,
        });
        time::sleep(Duration::from_secs(3600)).await;
        jobs.lock().unwrap().remove(&id);
    });
    Ok(response)
}

fn find(jobs: &Jobs, id: &str) -> Result<Arc<Job>, StatusCode> {
    jobs.lock()
        .unwrap()
        .get(id)
        .cloned()
        .ok_or(StatusCode::NOT_FOUND)
}

async fn status(
    State(jobs): State<Jobs>,
    Path(id): Path<String>,
) -> Result<Json<Value>, StatusCode> {
    let job = find(&jobs, &id)?;
    let finished = job.finished.get();
    let progress = job.progress.lock().unwrap();
    let error = finished.and_then(|f| f.result.as_ref().err());
    let state = match (finished, error) {
        (None, _) => "running",
        (_, Some(_)) => "failed",
        _ => "done",
    };
    Ok(Json(json!({
        "state": state,
        "elapsed_ms": finished.map_or_else(|| job.start.elapsed().as_millis(), |f| f.elapsed_ms),
        "best_n": progress.best_n,
        "n_max": job.n_max.get().copied().unwrap_or_default(),
        "phase": if finished.is_some() { state } else { progress.phase },
        "error": error,
    })))
}

async fn result(
    State(jobs): State<Jobs>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, StatusCode> {
    let job = find(&jobs, &id)?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/json"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=placements.json",
            ),
        ],
        job.output()?.text.clone(),
    ))
}

async fn report(
    State(jobs): State<Jobs>,
    Path(id): Path<String>,
) -> Result<Json<Value>, StatusCode> {
    let job = find(&jobs, &id)?;
    Ok(Json(job.output()?.report.clone()))
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let listener = TcpListener::bind(Cli::parse().bind).await?;
    let app = Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .route("/jobs", post(submit))
        .route("/jobs/{id}", get(status))
        .route("/jobs/{id}/result", get(result))
        .route("/jobs/{id}/report", get(report))
        .layer(DefaultBodyLimit::max(5 * 1024 * 1024))
        .fallback_service(ServeDir::new("web"))
        .with_state(Jobs::default());
    println!("http://{}", listener.local_addr()?);
    axum::serve(listener, app).await
}

#[test]
fn simultaneous_jobs_share_the_starting_budget() {
    assert_eq!([0, 1, 2, 3, 8].map(thread_budget), [8, 4, 2, 2, 2]);
}

#[cfg(test)]
#[tokio::test(start_paused = true)]
async fn finished_job_expires_even_without_further_requests() {
    let jobs = Jobs::default();
    let request = Request::new(axum::body::Body::from("{}"));
    let Json(response) = submit(State(jobs.clone()), request).await.unwrap();
    let id = response["id"].as_str().unwrap();
    let job = find(&jobs, id).unwrap();
    while job.finished.get().is_none() {
        task::yield_now().await;
    }
    assert!(job.output().is_err());
    time::advance(Duration::from_secs(3599)).await;
    assert!(find(&jobs, id).is_ok());
    time::sleep(Duration::from_secs(2)).await;
    assert!(jobs.lock().unwrap().is_empty());
}
