"""Compare HPFN benchmark CSVs against a baseline."""

import argparse
import csv
from dataclasses import dataclass
from datetime import date
from decimal import Decimal
from io import StringIO
from math import comb
from pathlib import Path
from statistics import fmean
from tempfile import TemporaryDirectory


COLUMNS = ("file", "n_max", "shelf_n", "b_n", "final_n", "ms", "ne_checker", "strategy", "attempts")


@dataclass(frozen=True)
class BenchRow:
    """The benchmark values used in the report for one file."""

    n_max: int
    b_n: int
    final_n: int
    ms: Decimal
    ne_checker: int
    attempts: int


def read_rows(path):
    """Read the complete rows from a snapshot of one benchmark CSV."""
    snapshot = path.read_text(encoding="utf-8-sig")
    reader = csv.DictReader(StringIO(snapshot), strict=True)
    missing = set(COLUMNS).difference(reader.fieldnames or ())
    if missing:
        raise ValueError(f"{path}: missing columns: {', '.join(sorted(missing))}")

    rows = {}
    try:
        for row in reader:
            if None in row or None in row.values() or not row["attempts"]:
                raise csv.Error("wrong number of fields or missing attempts")
            name = row["file"]
            if name in rows:
                raise ValueError(f"duplicate result for {name}")
            rows[name] = BenchRow(
                int(row["n_max"]), int(row["b_n"]), int(row["final_n"]),
                Decimal(row["ms"]), int(row["ne_checker"]), int(row["attempts"]),
            )
    except (csv.Error, ValueError, ArithmeticError) as error:
        line = reader.reader.line_num
        # An active benchmark can leave an unfinished record at the end of the snapshot.
        if not (isinstance(error, csv.Error) and not snapshot.endswith("\n")
                and line == snapshot.count("\n") + 1):
            raise ValueError(f"{path}, line {line}: {error}") from error
    return rows


def table(headers, rows):
    """Format a Markdown table, escaping cell delimiters and line breaks."""
    def line(cells):
        escaped = (
            str(cell).replace("\\", "\\\\").replace("|", r"\|").replace("\n", r"\n")
            for cell in cells
        )
        return "| " + " | ".join(escaped) + " |"

    return "\n".join([line(headers), line(["---"] * len(headers)), *(line(row) for row in rows)])


def summary_row(name, rows):
    """Aggregate the available rows for one experiment."""
    ratios = [row.final_n / row.n_max for row in rows if row.n_max > 0]
    return (
        name,
        len(rows),
        sum(row.n_max for row in rows),
        sum(row.final_n for row in rows),
        f"{fmean(ratios):.2%}" if ratios else "-",
        sum(row.b_n for row in rows),
        f"{fmean(row.attempts for row in rows):.1f}" if rows else "-",
        max((row.ms for row in rows), default="-"),
        sum(row.ne_checker > 0 for row in rows),
    )


def sign_test(wins, losses):
    """Return the two-sided exact binomial p-value for non-tied pairs."""
    count = wins + losses
    tail = sum(comb(count, k) for k in range(min(wins, losses) + 1))
    return min(1.0, (2 * tail) / (1 << count))


def paired_stats(rows, baseline):
    """Compare final_n for files both experiments have completed."""
    diffs = [rows[name].final_n - baseline[name].final_n for name in rows.keys() & baseline.keys()]
    wins = sum(diff > 0 for diff in diffs)
    losses = sum(diff < 0 for diff in diffs)
    return len(diffs), sum(diffs), wins, len(diffs) - wins - losses, losses, sign_test(wins, losses)


def per_file(experiments):
    """List all observed files using the first available n_max for each."""
    bounds = {}
    for rows in experiments.values():
        for name, row in rows.items():
            bounds.setdefault(name, row.n_max)
    for name in sorted(bounds):
        counts = [rows[name].final_n if name in rows else "-" for rows in experiments.values()]
        yield name, bounds[name], *counts


def compare(paths, baseline):
    """Build one report from the available CSVs in command-line order."""
    experiments, missing = {}, []
    for path in paths:
        try:
            rows = read_rows(path)
        except FileNotFoundError:
            missing.append(path)
            continue
        if path.stem in experiments:
            raise ValueError(f"duplicate experiment name: {path.stem}")
        experiments[path.stem] = rows

    summary_headers = (
        "Experiment", "Rows", "Sum n_max", "Sum final_n", "Mean final_n / n_max",
        "Sum b_n", "Mean attempts", "Max ms", "Rows with ne_checker > 0",
    )
    paired_headers = ("Experiment", "Common files", "Sum diff", "Wins", "Ties", "Losses", "Sign-test p-value")
    sections = [
        "# HPFN experiments",
        f"Date: {date.today().isoformat()}",
        "## Summary",
        table(summary_headers, (summary_row(name, rows.values()) for name, rows in experiments.items())),
        f"## Paired vs {baseline}",
    ]
    paired = []
    if baseline in experiments:
        for name, rows in experiments.items():
            if name != baseline:
                *counts, p_value = paired_stats(rows, experiments[baseline])
                paired.append((name, *counts, f"{p_value:.3f}"))
    else:
        sections.append("Baseline CSV unavailable.")
    sections.extend([
        table(paired_headers, paired),
        "## Per file",
        table(("File", "n_max", *experiments), per_file(experiments)),
    ])
    if missing:
        sections.extend(["## Missing", "\n".join(f"- `{path}`" for path in missing)])
    return ("\n\n".join(sections) + "\n").encode("ascii", errors="backslashreplace").decode("ascii")


def self_test():
    """Check paired results and report formatting on temporary CSVs."""
    def write_csv(path, rows, *, timing=False):
        with path.open("w", encoding="utf-8", newline="") as stream:
            writer = csv.writer(stream)
            writer.writerow(COLUMNS + (("best_ms", "trace") if timing else ()))
            for name, bound, b_n, final_n, ms, checker, attempts in rows:
                row = (name, bound, 0, b_n, final_n, ms, checker, "ab", attempts)
                extra = (1, f"shelf:0@0;race:{final_n}@1") if timing else ()
                writer.writerow(row + extra)

    with TemporaryDirectory() as temp:
        baseline = Path(temp) / "baseline.csv"
        candidate = Path(temp) / "candidate.csv"
        missing = Path(temp) / "missing.csv"
        write_csv(baseline, [
            ("a.json", 10, 3, 4, 10, 0, 1),
            ("b.json", 20, 4, 5, 11, 1, 2),
            ("c.json", 20, 3, 4, 9, -1, 3),
            ("d.json", 10, 2, 3, 8, 0, 4),
            ("e.json", 10, 1, 2, 7, 0, 5),
            ("t.json", 10, 7, 8, 6, 2, 6),
            ("z\u00e9.json", 0, 4, 6, 12.5, 0, 7),
        ])
        write_csv(candidate, [
            ("a.json", 11, 3, 5, 1, 0, 1),
            ("b.json", 20, 4, 7, 1, 0, 1),
            ("c.json", 20, 3, 7, 1, 0, 1),
            ("d.json", 10, 2, 7, 1, 0, 1),
            ("e.json", 10, 1, 7, 1, 0, 1),
            ("t.json", 10, 7, 8, 1, 0, 1),
            ("y.json", 100, 4, 99, 1, 0, 1),
        ], timing=True)
        with candidate.open("a", encoding="utf-8") as stream:
            stream.write("unfinished.json,10,0")

        baseline_rows, candidate_rows = read_rows(baseline), read_rows(candidate)
        *counts, p_value = paired_stats(candidate_rows, baseline_rows)
        assert counts == [6, 15, 5, 1, 0], counts
        assert abs(p_value - 0.0625) < 1e-9, p_value
        assert paired_stats(baseline_rows, candidate_rows) == (6, -15, 0, 1, 5, p_value)
        assert sign_test(1, 3) == 0.625
        assert paired_stats(baseline_rows, baseline_rows) == (7, 0, 0, 7, 0, 1.0)

        report = compare([candidate, baseline, missing], "baseline")
        assert report.startswith(f"# HPFN experiments\n\nDate: {date.today().isoformat()}\n")
        assert report.isascii()
        assert "| baseline | 7 | 80 | 32 | 35.83% | 24 | 4.0 | 12.5 | 2 |" in report
        assert any(f"| candidate | 6 | 15 | 5 | 1 | 0 | {p} |" in report for p in ("0.062", "0.063"))
        assert "| File | n_max | candidate | baseline |" in report
        assert "| a.json | 11 | 5 | 4 |" in report
        assert "| y.json | 100 | 99 | - |\n| z\\xe9.json | 0 | - | 6 |" in report
        assert "unfinished.json" not in report
        assert "## Missing\n\n- `" in report and report.endswith(f"{missing.name}`\n")

        write_csv(candidate, [])
        report = compare([baseline, candidate], "baseline")
        assert "| candidate | 0 | 0 | 0 | - | 0 | - | - | 0 |" in report
        assert "| candidate | 0 | 0 | 0 | 0 | 0 | 1.000 |" in report
        report = compare([baseline, missing], "missing")
        assert "Baseline CSV unavailable." in report
        assert "## Missing" in report and missing.name in report


def main():
    """Parse the command line and write the report or run the self-test."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", help="stem of the baseline CSV")
    parser.add_argument("--out", type=Path, help="destination Markdown file")
    parser.add_argument("--self-test", action="store_true", help="run the built-in checks")
    parser.add_argument("csvs", type=Path, nargs="*", metavar="CSV")
    args = parser.parse_args()
    if args.self_test:
        self_test()
        print("Self-test passed.")
        return
    if not (args.baseline and args.out and args.csvs):
        parser.error("--baseline, --out, and at least one CSV are required")
    try:
        report = compare(args.csvs, args.baseline)
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(report, encoding="utf-8", newline="\n")
    except (OSError, ValueError, ArithmeticError, csv.Error) as error:
        parser.exit(1, f"compare: {error}\n")


if __name__ == "__main__":
    main()
