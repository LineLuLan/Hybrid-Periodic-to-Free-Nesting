use hpfn::{
    io::parse_instance,
    validate::{Mode, validate},
};
use reqwest::blocking::Client;
use serde_json::Value;
use std::{
    io::{BufRead, BufReader},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn real_upload_progress_and_checked_download() {
    // A child isolates the environment override from other tests. Let the OS pick
    // the port and use the bound address the server prints after listening.
    let mut server = Server(
        Command::new(env!("CARGO_BIN_EXE_hpfn-server"))
            .args(["--bind", "127.0.0.1:0"])
            .env("HPFN_DEADLINE_SECS", "10")
            .env_remove("HPFN_KEEP")
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut address = String::new();
    BufReader::new(server.0.stdout.take().unwrap())
        .read_line(&mut address)
        .unwrap();
    let base = address.trim();
    assert!(base.starts_with("http://127.0.0.1:"));
    let client = Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    let get = |path: &str| client.get(format!("{base}{path}")).send().unwrap();
    let post = |body: String| {
        client
            .post(format!("{base}/jobs"))
            .body(body)
            .send()
            .unwrap()
    };
    assert_eq!(get("/healthz").text().unwrap(), "ok");
    assert_eq!(get("/jobs/missing").status(), 404);
    assert_eq!(post(" ".repeat(5 * 1024 * 1024 + 1)).status(), 413);

    let input = std::fs::read_to_string("data/train/set_000040.json").unwrap();
    let inst = parse_instance(&input).unwrap();
    let start = Instant::now();
    let id = post(input).json::<Value>().unwrap();
    let path = format!("/jobs/{}", id["id"].as_str().unwrap());
    for suffix in ["result", "report"] {
        assert_eq!(get(&format!("{path}/{suffix}")).status(), 409);
    }

    // A failed second job must not overwrite the first job's progress.
    let bad = post("{}".into()).json::<Value>().unwrap();
    let failed = format!("/jobs/{}", bad["id"].as_str().unwrap());
    assert_ne!(failed, path);
    let mut best = 0;
    let mut saw_shelf = false;
    let done = loop {
        assert!(
            start.elapsed() < Duration::from_secs(13),
            "deadline ignored"
        );
        let status = get(&path).json::<Value>().unwrap();
        assert!(status["error"].is_null(), "{status}");
        let n = status["best_n"].as_u64().unwrap();
        assert!(n >= best);
        best = n;
        if status["state"] == "done" {
            break status;
        }
        assert_eq!(status["state"], "running");
        saw_shelf |= best > 0 && status["phase"] == "cells";
        thread::sleep(Duration::from_millis(100));
    };
    assert!(saw_shelf && best >= 1);
    assert_eq!(done["n_max"], inst.n_max());
    assert!((8000..=11000).contains(&done["elapsed_ms"].as_u64().unwrap()));
    let error = get(&failed).json::<Value>().unwrap();
    assert_eq!(error["state"], "failed");
    assert!(error["error"].is_string());
    assert_eq!(get(&format!("{failed}/result")).status(), 409);

    let result = get(&format!("{path}/result"));
    assert_eq!(
        result.headers()["content-disposition"],
        "attachment; filename=placements.json"
    );
    let text = result.text().unwrap();
    let report = get(&format!("{path}/report")).json::<Value>().unwrap();
    for (name, mode) in [("strict", Mode::Strict), ("checker", Mode::Checker)] {
        let expected = validate(&inst, &text, mode).unwrap();
        assert_eq!(report[name]["Ne"], 0);
        assert_eq!(expected.ne, 0);
        assert_eq!(report[name]["Nf"], best);
        assert_eq!(expected.n_valid as u64, best);
        assert!((report[name]["WA"].as_f64().unwrap() - expected.wa).abs() < 1e-6);
        assert!((report[name]["min_gap"].as_f64().unwrap() - expected.min_gap).abs() < 1e-9);
    }
    assert_eq!(get(&path).json::<Value>().unwrap(), done);
}
