"""Check public archive extraction, chronological matching, and reported errors."""
import hashlib
import json
import math
import statistics
import sys
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZipFile

NS = "{http://schemas.openxmlformats.org/spreadsheetml/2006/main}"
SERIES = ("production", "housing", "payrolls")
CODES = ("IPT", "HSTARTS", "EMPLOY")
HORIZONS = (1, 3)
METHODS = ("Last level", "Same months last year", "Previous change", "Typical recent change", "Similar earlier conditions")


def month(date):
    return int(date[:4]) * 12 + int(date[5:7]) - 1


def iso(index):
    year, month0 = divmod(index, 12)
    return f"{year:04d}-{month0 + 1:02d}-01"


def column(address):
    result = 0
    for char in address:
        if not char.isalpha():
            break
        result = result * 26 + ord(char) - 64
    return result


def values(path, code):
    with ZipFile(path) as book:
        strings = ["".join(item.itertext()) for item in ET.fromstring(book.read("xl/sharedStrings.xml"))]
        cells = {}
        rows = {}
        for _, node in ET.iterparse(book.open("xl/worksheets/sheet1.xml"), events=("end",)):
            if node.tag != NS + "row":
                continue

            def content(cell):
                value = cell.findtext(NS + "v", "")
                return strings[int(value)] if value and cell.get("t") == "s" else value

            data = list(node)
            if data and data[0].get("r", "").startswith("A") and column(data[0].get("r")) == 1:
                first = content(data[0])
                if node.get("r") == "1":
                    assert first == "DATE"
                    for cell in data[1:]:
                        label = content(cell)
                        assert label.startswith(code)
                        y, m = map(int, label[len(code):].split("M"))
                        date = (y + (1900 if y >= 50 else 2000)) * 12 + m - 1
                        if month("2004-01") <= date <= month("2026-10"):
                            cells[column(cell.get("r"))] = date
                            rows[date] = [None] * 13
                elif first:
                    y, m = map(int, first.split(":"))
                    period = y * 12 + m - 1
                    if month("2004-01") - 13 <= period < month("2026-10"):
                        for cell in data[1:]:
                            when = cells.get(column(cell.get("r")))
                            if when is None or not 1 <= when - period <= 13:
                                continue
                            raw = content(cell)
                            rows[when][when - period - 1] = None if raw in {"", "#N/A"} else float(raw)
            node.clear()
        return rows


def growth(rows, release, end, start):
    levels = rows.get(release)
    if not levels or levels[end - 1] is None or levels[start - 1] is None:
        return None
    return round(100 * math.log(levels[end - 1] / levels[start - 1]), 8)


def features(all_rows, origin):
    row = [growth(rows, origin, 1, lag) for rows in all_rows for lag in (2, 4)]
    return None if None in row else row


def close(left, right):
    assert math.isclose(left, right, rel_tol=2e-8, abs_tol=3e-8), (left, right)


def check_case(all_rows, section, case):
    origin = month(case["origin"])
    horizon = section["horizon"]
    source = all_rows[SERIES.index(section["indicator"])]
    actual = growth(source, origin + horizon, 1, horizon + 1)
    close(case["observed"], actual)
    inputs = features(all_rows, origin)
    for left, right in zip(case["features"], inputs, strict=True):
        close(left, right)
    training = []
    for when in range(origin - 120, origin - horizon + 1):
        candidate = features(all_rows, when)
        label = growth(source, when + horizon, 1, horizon + 1)
        if candidate is not None and label is not None:
            training.append((when, candidate, label))
    assert len(training) == case["fitting_cases"]
    scales = []
    for feature in zip(*(entry for _, entry, _ in training)):
        center = statistics.median(feature)
        scales.append(max(0.05, statistics.median(abs(value - center) for value in feature)))
    ranked = sorted(training, key=lambda row: (sum(
        abs(left - right) / scale for left, right, scale in zip(inputs, row[1], scales, strict=True)
    ), row[0]))
    close(case["predictions"][4], statistics.median(row[2] for row in ranked[:12]))
    assert set(case["matched_origins"]) == {iso(row[0]) for row in ranked[:12]}


def main():
    report_path, source_dir = map(Path, sys.argv[1:])
    report = json.loads(report_path.read_text())
    assert report["recipe"] == "multi-indicator-vintage-study-1"
    source_rows = []
    for key, code, archive in zip(SERIES, CODES, report["input"]["archives"], strict=True):
        assert archive["indicator"] == key
        path = source_dir / (key + ".xlsx")
        assert hashlib.sha256(path.read_bytes()).hexdigest() == archive["workbook_sha256"]
        rows = values(path, code)
        assert len(rows) >= 270
        assert archive["vintages"] == [{"month": iso(when), "levels": levels} for when, levels in sorted(rows.items())]
        source_rows.append(rows)
    coverage = []
    for section in report["sections"]:
        horizon = section["horizon"]
        checks = section["evaluation"]
        calibration = section["calibration"]
        assert horizon in HORIZONS and len(checks) >= 48 and len(calibration) >= 24
        assert len(checks) + len(calibration) + len(section["exclusions"]) == 148
        for case in calibration + checks:
            assert month(case["outcome_archive"]) - month(case["origin"]) == horizon
            assert case["latest_training_release"] <= case["origin"]
            assert all(month(match) + horizon <= month(case["origin"]) for match in case["matched_origins"])
        for case in (checks[0], checks[len(checks) // 2], checks[-1]):
            check_case(source_rows, section, case)
        for metric in section["metrics"]:
            method = metric["method"]
            errors = [abs(case["observed"] - case["predictions"][method]) for case in checks]
            close(metric["mean_absolute_error"], statistics.mean(errors))
            calibration_errors = sorted(abs(case["observed"] - case["predictions"][method]) for case in calibration)
            k = min(len(calibration_errors), math.ceil(0.9 * (len(calibration_errors) + 1)))
            close(metric["range_half_width"], calibration_errors[k - 1])
            assert metric["covered"] == sum(error <= calibration_errors[k - 1] + 1e-10 for error in errors)
        best = min(section["metrics"][:4], key=lambda row: (row["calibration_mae"], row["method"]))
        assert section["strongest_calibration"] == best["method"]
        coverage.append({
            "indicator": section["indicator"], "horizon": horizon, "matched": len(checks),
            "calibration": len(calibration), "excluded": len(section["exclusions"]),
            "strongest_calibration": METHODS[best["method"]], "metrics": section["metrics"],
            "comparisons": section["comparisons"], "retrospective_pass": section["retrospective_pass"],
        })
    assert len(coverage) == 6
    print(json.dumps({"recipe": report["recipe"], "input_sha256": report["input_sha256"],
                      "sources": [{"indicator": archive["indicator"], "sha256": archive["workbook_sha256"],
                                   "archive_months": len(archive["vintages"])} for archive in report["input"]["archives"]],
                      "sections": coverage}, indent=2))


if __name__ == "__main__":
    main()
