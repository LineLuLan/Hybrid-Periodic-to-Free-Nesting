"""Summarize the benchmark CSVs available in this checkout and its sibling lab."""

import argparse
import csv
from decimal import Decimal
import io
from pathlib import Path
import statistics
import sys


SCHEDULED_BENCHMARKS = ("bench_a_s0.csv", "bench_ab_s0.csv", "bench_ab_s8.csv")
# Require only the fields used by both generations of bench reports.
BENCH_COLUMNS = ("file", "n_max", "shelf_n", "final_n", "ms", "ne_checker", "strategy")
UNAVAILABLE = "—"


def read_rows(path, columns, notes):
    try:
        snapshot = path.read_text(encoding="utf-8-sig")
    except FileNotFoundError:
        notes.append(f"Missing {path}")
        return None

    reader = csv.DictReader(io.StringIO(snapshot), strict=True)
    if not reader.fieldnames:
        notes.append(f"Empty {path}")
        return None
    missing = set(columns).difference(reader.fieldnames)
    if missing:
        raise ValueError(f"{path}: missing columns: {', '.join(sorted(missing))}")

    rows = []
    try:
        for row in reader:
            if None in row or None in row.values():
                raise csv.Error("wrong number of fields")
            rows.append(row)
    except csv.Error as error:
        # An append may have been in progress when the snapshot was read.
        if not snapshot.endswith("\n") and reader.reader.line_num == snapshot.count("\n") + 1:
            notes.append(f"Skipped incomplete final row in {path}")
        else:
            raise ValueError(f"{path}, line {reader.reader.line_num}: {error}") from error
    return rows


def table(headers, rows):
    def line(cells):
        escaped = (str(cell).replace("\\", "\\\\").replace("|", r"\|") for cell in cells)
        return "| " + " | ".join(escaped) + " |"

    return "\n".join([line(headers), line(["---"] * len(headers)), *(line(row) for row in rows)])


def totals(source, rows, result, checker=None, timing=False):
    bounds = [int(row["n_max"]) for row in rows]
    counts = [int(row[result]) for row in rows]
    ratios = [count / bound for count, bound in zip(counts, bounds) if bound > 0]
    failed = UNAVAILABLE
    if checker == "valid_checker":
        failed = sum({"true": 0, "false": 1}[row[checker].lower()] for row in rows)
    elif checker:
        failed = sum(int(row[checker]) != 0 for row in rows)
    return (
        source,
        result,
        len(rows),
        sum(bounds),
        sum(counts),
        f"{statistics.fmean(ratios):.2%}" if ratios else UNAVAILABLE,
        max(Decimal(row["ms"]) for row in rows) if timing and rows else UNAVAILABLE,
        failed,
    )


def comparison(benchmarks, ab_rows):
    runs = {}
    shelf = {}
    for source, rows in benchmarks.items():
        for row in rows:
            name = row["file"]
            base = (int(row["n_max"]), int(row["shelf_n"]))
            if shelf.setdefault(name, base) != base:
                raise ValueError(f"{source}: conflicting n_max or shelf_n for {name}")
            run = runs.setdefault((Path(source).stem, row["strategy"]), {})
            if name in run:
                raise ValueError(f"{source}: duplicate result for {name} ({row['strategy']})")
            run[name] = int(row["final_n"])

    columns = sorted(runs)
    headers = ["File", "n_max", "Shelf", "A", "B"]
    headers.extend(f"{source} ({strategy})" for source, strategy in columns)
    ab_by_file = {}
    for row in ab_rows:
        name = row["file"]
        if name in ab_by_file:
            raise ValueError(f"ab50.csv: duplicate result for {name}")
        ab_by_file[name] = row

    rows = []
    for name in sorted(shelf.keys() & ab_by_file.keys()):
        n_max, shelf_n = shelf[name]
        ab = ab_by_file[name]
        if int(ab["n_max"]) != n_max:
            raise ValueError(f"ab50.csv: n_max for {name} differs from the bench CSVs")
        run_counts = [runs[column].get(name, UNAVAILABLE) for column in columns]
        rows.append([name, n_max, shelf_n, ab["A_n"], ab["B_n"], *run_counts])
    return table(headers, rows) if rows else "No files in common between ab50.csv and the bench CSVs."


def summarize(root):
    results = root / "results"
    notes, summary, benchmarks = [], [], {}
    bench_names = set(SCHEDULED_BENCHMARKS) | {path.name for path in results.glob("bench_*.csv")}
    for name in sorted(bench_names):
        rows = read_rows(results / name, BENCH_COLUMNS, notes)
        if rows is not None:
            benchmarks[name] = rows
            summary.append(totals(name, rows, "final_n", checker="ne_checker", timing=True))

    ab_path = root.parent / "hpfn-lab" / "results" / "ab50.csv"
    ab_rows = read_rows(ab_path, ("file", "n_max", "A_n", "B_n", "A_ne"), notes)
    if ab_rows is not None:
        summary.append(totals(ab_path.name, ab_rows, "A_n", checker="A_ne"))
        summary.append(totals(ab_path.name, ab_rows, "B_n"))

    p1_path = results / "p1_host.csv"
    p1_rows = read_rows(p1_path, ("file", "n_max", "n", "ms", "valid_checker"), notes)
    if p1_rows is not None:
        summary.append(totals(p1_path.name, p1_rows, "n", checker="valid_checker", timing=True))

    headers = (
        "Source", "Result", "Files", "Sum n_max", "Sum result",
        "Mean result / n_max", "Max ms", "Checker failures",
    )
    sections = [
        "# Benchmark summary",
        "Mean ratios average the per-file ratios for positive `n_max`. Checker failures count rows with "
        "nonzero `ne_checker`, nonzero `A_ne` for A, or `valid_checker=false` for shelf. "
        f"{UNAVAILABLE} indicates unavailable data.",
        table(headers, summary),
        "## Per-file comparison",
        comparison(benchmarks, ab_rows or []),
    ]
    if notes:
        sections.extend(["## Source notes", "\n".join(f"- {note}" for note in notes)])
    return "\n\n".join(sections) + "\n", notes


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", required=True, type=Path, help="destination Markdown file")
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[1]
    try:
        report, notes = summarize(root)
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(report, encoding="utf-8")
    except (OSError, ValueError, ArithmeticError, KeyError, csv.Error) as error:
        parser.exit(1, f"summarize: {error}\n")
    for note in notes:
        print(note, file=sys.stderr)


if __name__ == "__main__":
    main()
