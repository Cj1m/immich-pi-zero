#!/usr/bin/env python3
"""Compare upstream e2e results with the checked-in baseline."""

from __future__ import annotations

import argparse
import json
import os
from collections import Counter, defaultdict
from pathlib import Path
from typing import Any

CATEGORIES = (
    "not-implemented",
    "out-of-scope-pi",
    "harness-incompatibility",
)


def load_json(path: Path) -> Any:
    return json.loads(path.read_text())


def vitest_tests(report: dict[str, Any], suite: str) -> list[dict[str, str]]:
    tests: list[dict[str, str]] = []
    for file_result in report.get("testResults", []):
        file_name = Path(file_result.get("name", "")).name
        for assertion in file_result.get("assertionResults", []):
            title = " > ".join(
                [part for part in assertion.get("ancestorTitles", []) + [assertion.get("title", "")] if part]
            )
            status = assertion.get("status", "failed")
            tests.append(
                {
                    "id": f"{suite}:{file_name} > {title}",
                    "suite": suite,
                    "file": file_name,
                    "title": title,
                    "status": "passed" if status == "passed" else "failed",
                }
            )
    return uniquify(tests)


def playwright_tests(report: dict[str, Any], suite: str) -> list[dict[str, str]]:
    tests: list[dict[str, str]] = []

    def walk(node: dict[str, Any], titles: list[str], file_name: str) -> None:
        current_file = Path(node.get("file") or file_name).name
        for spec in node.get("specs", []):
            title = " > ".join(titles + [spec.get("title", "")])
            ok = spec.get("ok", False)
            tests.append(
                {
                    "id": f"{suite}:{current_file} > {title}",
                    "suite": suite,
                    "file": current_file,
                    "title": title,
                    "status": "passed" if ok else "failed",
                }
            )
        for child in node.get("suites", []):
            walk(child, titles + [child.get("title", "")], current_file)

    for suite_node in report.get("suites", []):
        walk(suite_node, [suite_node.get("title", "")] if suite_node.get("title") else [], suite_node.get("file", ""))
    return uniquify(tests)


def uniquify(tests: list[dict[str, str]]) -> list[dict[str, str]]:
    """Give repeated parameterized titles a stable case index.

    Vitest reports every `it.each` row under the same title when the title does
    not interpolate the case. Collapsing those rows hid a passing PNG upload
    behind a failing RAW upload, and the baseline flipped with whichever case
    happened to be last.
    """
    counts: dict[str, int] = {}
    for item in tests:
        counts[item["id"]] = counts.get(item["id"], 0) + 1
    seen: dict[str, int] = {}
    unique: list[dict[str, str]] = []
    for item in tests:
        test_id = item["id"]
        if counts[test_id] > 1:
            seen[test_id] = seen.get(test_id, 0) + 1
            item = dict(item)
            item["id"] = f"{test_id} [{seen[test_id]}]"
            item["title"] = f"{item['title']} [{seen[test_id]}]"
        unique.append(item)
    return unique


def markdown_table(rows: list[tuple[str, ...]], headers: tuple[str, ...]) -> str:
    lines = ["| " + " | ".join(headers) + " |", "| " + " | ".join("---" for _ in headers) + " |"]
    for row in rows:
        lines.append("| " + " | ".join(row) + " |")
    return "\n".join(lines)


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--baseline", type=Path, required=True)
    parser.add_argument("--api-json", type=Path)
    parser.add_argument("--maintenance-json", type=Path)
    parser.add_argument("--web-json", type=Path)
    parser.add_argument("--web-maintenance-json", type=Path)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--summary", type=Path)
    parser.add_argument("--version", required=True)
    args = parser.parse_args()

    baseline = load_json(args.baseline)
    expected_fail = {}
    for category in CATEGORIES:
        for test_id in baseline.get("expectedFailures", {}).get(category, []):
            expected_fail[test_id] = category
    passing_baseline = set(baseline.get("passing", []))

    results: list[dict[str, str]] = []
    if args.api_json and args.api_json.is_file():
        results.extend(vitest_tests(load_json(args.api_json), "api"))
    if args.maintenance_json and args.maintenance_json.is_file():
        results.extend(vitest_tests(load_json(args.maintenance_json), "api-maintenance"))
    if args.web_json and args.web_json.is_file():
        results.extend(playwright_tests(load_json(args.web_json), "web"))
    if args.web_maintenance_json and args.web_maintenance_json.is_file():
        results.extend(playwright_tests(load_json(args.web_maintenance_json), "web-maintenance"))

    by_id = {item["id"]: item for item in results}
    regressions = []
    newly_passing = []
    unexpected_failures = []
    expected_still_failing = []

    for test_id in sorted(passing_baseline):
        current = by_id.get(test_id)
        if current is None or current["status"] != "passed":
            regressions.append(test_id)

    for item in results:
        test_id = item["id"]
        if item["status"] == "passed":
            if test_id not in passing_baseline:
                newly_passing.append(test_id)
        else:
            if test_id in expected_fail:
                expected_still_failing.append(test_id)
            elif test_id not in passing_baseline:
                unexpected_failures.append(test_id)

    def suite_counts(suite_prefix: str) -> dict[str, int]:
        items = [item for item in results if item["suite"] == suite_prefix or item["suite"].startswith(suite_prefix)]
        return {
            "total": len(items),
            "passed": sum(1 for item in items if item["status"] == "passed"),
            "failed": sum(1 for item in items if item["status"] != "passed"),
        }

    api_items = [item for item in results if item["suite"].startswith("api")]
    web_items = [item for item in results if item["suite"].startswith("web")]

    category_counts = Counter(expected_fail[test_id] for test_id in expected_still_failing)
    fail_by_file = Counter(item["file"] for item in results if item["status"] != "passed")

    report = {
        "version": args.version,
        "totals": {
            "all": {
                "total": len(results),
                "passed": sum(1 for item in results if item["status"] == "passed"),
                "failed": sum(1 for item in results if item["status"] != "passed"),
            },
            "api": {
                "total": len(api_items),
                "passed": sum(1 for item in api_items if item["status"] == "passed"),
                "failed": sum(1 for item in api_items if item["status"] != "passed"),
            },
            "web": {
                "total": len(web_items),
                "passed": sum(1 for item in web_items if item["status"] == "passed"),
                "failed": sum(1 for item in web_items if item["status"] != "passed"),
            },
        },
        "regressions": regressions,
        "newlyPassing": newly_passing,
        "unexpectedFailures": unexpected_failures,
        "expectedFailuresStillFailing": {
            category: [test_id for test_id in expected_still_failing if expected_fail[test_id] == category]
            for category in CATEGORIES
        },
        "failuresByFile": dict(fail_by_file.most_common()),
        "results": results,
    }
    args.out.write_text(json.dumps(report, indent=2) + "\n")

    lines = [
        f"# Upstream Immich e2e parity (v{args.version})",
        "",
        markdown_table(
            [
                ("API", str(report["totals"]["api"]["passed"]), str(report["totals"]["api"]["failed"]), str(report["totals"]["api"]["total"])),
                ("Web", str(report["totals"]["web"]["passed"]), str(report["totals"]["web"]["failed"]), str(report["totals"]["web"]["total"])),
                ("All", str(report["totals"]["all"]["passed"]), str(report["totals"]["all"]["failed"]), str(report["totals"]["all"]["total"])),
            ],
            ("Suite", "Passed", "Failed", "Total"),
        ),
        "",
        "## Expected failures still failing",
        "",
        markdown_table(
            [(category, str(category_counts.get(category, 0))) for category in CATEGORIES],
            ("Category", "Count"),
        ),
        "",
        f"Regressions (passing baseline now failing): **{len(regressions)}**",
        f"Newly passing (tighten the baseline): **{len(newly_passing)}**",
        f"Failures not yet listed in the baseline: **{len(unexpected_failures)}**",
        "",
    ]
    if regressions:
        lines += ["## Regressions", ""] + [f"- `{item}`" for item in regressions] + [""]
    if newly_passing:
        lines += ["## Newly passing", ""] + [f"- `{item}`" for item in newly_passing] + [""]
    if unexpected_failures:
        lines += ["## Failures missing from the baseline", ""] + [f"- `{item}`" for item in unexpected_failures] + [""]
    lines += ["## Failures by file", ""]
    lines += [f"- `{name}`: {count}" for name, count in fail_by_file.most_common()]
    lines.append("")
    summary = "\n".join(lines)
    if args.summary:
        args.summary.write_text(summary)
    print(summary)

    step_summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if step_summary:
        with open(step_summary, "a", encoding="utf-8") as handle:
            handle.write(summary)
            handle.write("\n")

    if regressions:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
