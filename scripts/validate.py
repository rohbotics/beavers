#!/usr/bin/env python3
"""Run Rust checks and rendered workflows; retain logs and a browsable report."""
import argparse
import html
import json
import os
from pathlib import Path
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parent.parent
CONTESTS = {"fd": "Field Day", "cqp": "California QSO Party", "pota": "POTA activation"}
SCENES = {
    "setup": "Setup",
    "setup-minimum": "Setup — minimum window size",
    "park-search-minimum": "Park search — minimum window size",
    "park-location-minimum": "Park location selection — minimum window size",
    "setup-minimum-dark": "Setup dialog — dark mode at minimum size",
    "empty": "Ready to log",
    "logged": "Contact logged",
    "correction": "Correcting a contact",
    "correction-minimum": "Correcting a contact — minimum window size",
    "populated": "61 fictional contacts — start of log",
    "populated-draft": "Contact entry — NATO readbacks and duplicate warning",
    "populated-middle": "61 fictional contacts — middle of log",
    "populated-end": "61 fictional contacts — end of log",
    "populated-minimum": "61 fictional contacts — scrolled at minimum size",
    "review": "Review and export",
    "review-minimum": "Review dialog — minimum window size",
    "review-minimum-dark": "Review dialog — dark mode at minimum size",
    "minimum-dark": "Dark mode — minimum window size",
    "scale-150": "Display scaling — 150%",
    "operator": "Operator display",
    "reopened": "Reopened saved log",
}


def screenshot_order(filename):
    contest, _, scene = filename.removesuffix(".png").partition("-")
    return (list(CONTESTS).index(contest) if contest in CONTESTS else len(CONTESTS),
            list(SCENES).index(scene) if scene in SCENES else len(SCENES), filename)


def screenshot_gallery(screenshots):
    parts = []
    previous_contest = None
    for filename in screenshots:
        contest, _, scene = filename.removesuffix(".png").partition("-")
        if contest != previous_contest:
            parts.append(f'<h2>{html.escape(CONTESTS.get(contest, contest))}</h2>')
            previous_contest = contest
        label = html.escape(SCENES.get(scene, scene))
        path = html.escape(filename, quote=True)
        parts.append(f'<figure><figcaption>{label}</figcaption>'
                     f'<a href="{path}"><img loading="lazy" alt="{label}" '
                     f'src="{path}"></a></figure>')
    return "".join(parts)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ui-only", action="store_true", help="only rendered workflows")
    parser.add_argument("--offline", action="store_true", help="use cached Cargo dependencies")
    parser.add_argument("--output", type=Path, default=ROOT / "target/ui-validation")
    args = parser.parse_args()
    out = args.output.resolve()
    out.mkdir(parents=True, exist_ok=True)
    # Remove only this runner's previous screenshots: failures must not show stale images.
    for pattern in ("fd-*.png", "cqp-*.png"):
        for old in out.glob(pattern):
            old.unlink()
    env = dict(os.environ, LOGGER_UI_ARTIFACTS=str(out))
    cargo_flags = ["--locked"] + (["--offline"] if args.offline else [])
    steps = [] if args.ui_only else [
        ("format", ["cargo", "fmt", "--all", "--", "--check"]),
        ("clippy", ["cargo", "clippy", *cargo_flags, "--all-targets", "--", "-D", "warnings"]),
        ("tests", ["cargo", "test", *cargo_flags]),
    ]
    steps.append(("rendered", ["cargo", "test", *cargo_flags, "--bin", "beavers",
                              "rendered_workflows", "--", "--ignored", "--nocapture"]))
    results = []
    try:
        for name, command in steps:
            print(f"\n[{name}] {' '.join(command)}", flush=True)
            start = time.monotonic()
            with (out / f"{name}.log").open("w") as log:
                try:
                    result = subprocess.run(command, cwd=ROOT, env=env, stdout=log,
                                            stderr=subprocess.STDOUT, timeout=900)
                    code = result.returncode
                except subprocess.TimeoutExpired:
                    log.write("\nValidation exceeded 900 seconds.\n")
                    code = 124
            print((out / f"{name}.log").read_text(), end="", flush=True)
            results.append(dict(name=name, command=command, exit_code=code,
                                seconds=round(time.monotonic() - start, 2)))
    finally:
        screenshots = sorted((p.name for p in out.glob("*.png")), key=screenshot_order)
        report = dict(steps=results, screenshots=screenshots,
                      visual_review="required; passing checks do not establish layout quality")
        (out / "report.json").write_text(json.dumps(report, indent=2) + "\n")
        status = "PASS" if len(results) == len(steps) and all(
            r["exit_code"] == 0 for r in results) else "FAIL / INCOMPLETE"
        rows = "".join(f'<li><a href="{r["name"]}.log">{r["name"]}</a>: '
                       f'{r["exit_code"]} ({r["seconds"]}s)</li>' for r in results)
        figures = screenshot_gallery(screenshots)
        (out / "index.html").write_text(
            '<!doctype html><meta charset="utf-8"><title>Beavers validation</title>'
            '<style>body{font:16px system-ui;margin:24px;background:#eee;color:#222}'
            'figure{margin:24px 0}img{max-width:100%;border:1px solid #888}'
            'figcaption{margin:8px 0;font-weight:bold}</style>'
            f'<h1>Beavers validation: {status}</h1><ul>{rows}</ul>'
            '<p>Review the actual images for clipping, overlap, hierarchy, contrast and '
            'legibility. Screenshots use installed fonts; this is not a pixel baseline.</p>'
            + figures)
        print(f"\nReport: {out / 'index.html'}", flush=True)
    return 0 if all(r["exit_code"] == 0 for r in results) and len(results) == len(steps) else 1


if __name__ == "__main__":
    sys.exit(main())
