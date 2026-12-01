"""Check the date joins, representative tree fits and evaluation against the original files."""
import hashlib
import json
import math
import statistics
import sys
from pathlib import Path

from verify_outlook import CODES, SERIES, close, growth, iso, month, values


def fit_trees(examples, actual_signals):
    observed = [outcome for _, outcome in examples]
    rows = [signal for signal, _ in examples]
    start = statistics.median(observed)
    predictions = [start] * len(rows)
    estimate = start
    split_counts = [0] * len(actual_signals)

    def grow(index, depth, residuals, signs):
        if depth == 0 or len(index) < 16:
            return statistics.median(residuals[i] for i in index)
        full_sum = sum(signs[i] for i in index)
        best = full_sum * full_sum / len(index)
        picked = None
        for feature, _ in enumerate(actual_signals):
            ascending = sorted(index, key=lambda row: (rows[row][feature], row))
            running = 0
            for boundary, (left, right) in enumerate(zip(ascending, ascending[1:]), 1):
                running += signs[left]
                remaining = len(ascending) - boundary
                if min(boundary, remaining) < 8 or rows[left][feature] == rows[right][feature]:
                    continue
                score = running * running / boundary + (full_sum - running) ** 2 / remaining
                if score > best + 1e-12:
                    best = score
                    picked = feature, rows[left][feature], ascending[:boundary], ascending[boundary:]
        if picked is None:
            return statistics.median(residuals[i] for i in index)
        feature, edge, left, right = picked
        split_counts[feature] += 1
        return feature, edge, grow(left, depth - 1, residuals, signs), grow(right, depth - 1, residuals, signs)

    def predict(node, signal):
        while isinstance(node, tuple):
            feature, edge, lower, upper = node
            node = lower if signal[feature] <= edge else upper
        return node

    for _ in range(24):
        residuals = [actual - predicted for actual, predicted in zip(observed, predictions, strict=True)]
        signs = [int(error > 0.0) - int(error < 0.0) for error in residuals]
        tree = grow(list(range(len(rows))), 2, residuals, signs)
        predictions = [before + 0.12 * predict(tree, row) for before, row in zip(predictions, rows, strict=True)]
        estimate += 0.12 * predict(tree, actual_signals)
    return estimate, split_counts


def main():
    report_file, source_dir = map(Path, sys.argv[1:])
    report = json.loads(report_file.read_text())
    assert report["recipe"] == "monthly-tree-workbench-1"
    assert report["input"]["target"] == "EMPLOY"
    plan = report["input"]["plan"]
    assert list(plan.values()) == ["2004-01-01", "2014-01-01", "2018-09-01", "2019-01-01", "2026-07-01"]
    workbooks = {}
    for key, code, archive in zip(SERIES, CODES, report["input"]["data"]["archives"], strict=True):
        file = source_dir / (key + ".xlsx")
        assert hashlib.sha256(file.read_bytes()).hexdigest() == archive["workbook_sha256"]
        workbook = values(file, code)
        assert archive["vintages"] == [{"month": iso(when), "levels": levels} for when, levels in sorted(workbook.items())]
        workbooks[code] = workbook
    source_ids = sorted(workbooks)
    target = workbooks["EMPLOY"]
    labels = {when: growth(target, when + 1, 1, 2) for when in range(month(plan["from"]), month(plan["through"]) + 1)}
    signals = {
        when: [growth(workbooks[code], when, 1, lag) for code in source_ids for lag in (2, 4)]
        for when in labels
    }
    for index, source in enumerate(report["sources"]):
        assert source["id"] == source_ids[index] and source["examined_months"] == len(labels)
        assert source["complete_months"] == sum(None not in row[2 * index:2 * index + 2] for row in signals.values())

    rules = [(plan["calibration_from"], plan["calibration_through"], "calibration"),
             (plan["evaluation_from"], plan["through"], "evaluation")]
    exclusions = {case["origin"]: case["reason"] for case in report["excluded"]}
    for first, last, phase in rules:
        by_date = {case["origin"]: case for case in report[phase]}
        for when in range(month(first), month(last) + 1):
            date = iso(when)
            training = [(signals[earlier], labels[earlier]) for earlier in range(when - 120, when)
                        if labels.get(earlier) is not None and None not in signals[earlier]]
            available = [earlier for earlier in range(when - 120, when) if labels.get(earlier) is not None]
            pairs = sum(right == left + 1 for left, right in zip(available, available[1:]))
            seasonal = growth(target, when, 12, 13)
            if None in signals[when]:
                absent = [code for i, code in enumerate(source_ids) if None in signals[when][2*i:2*i+2]]
                assert exclusions[date] == {"kind": "missing_signals", "sources": absent}
            elif labels[when] is None:
                assert exclusions[date]["kind"] == "missing_outcome"
            elif seasonal is None:
                assert exclusions[date]["kind"] == "missing_season"
            elif len(training) < 60 or pairs < 60:
                assert exclusions[date]["kind"] == "insufficient_history"
            else:
                case = by_date[date]
                assert case["training_cases"] == len(training)
                assert month(case["latest_training_label"]) <= when
                assert month(case["outcome_known_by"]) == when + 1
                close(case["observed"], labels[when])
                close(case["predictions"][1], seasonal)
                close(case["predictions"][3], statistics.median(y for _, y in training))
                for observed_feature, expected_feature in zip(case["features"], signals[when], strict=True):
                    close(observed_feature, expected_feature)
                if date in ("2014-01-01", "2019-09-01", "2020-04-01", "2023-03-01", "2026-07-01"):
                    prediction, splits = fit_trees(training, signals[when])
                    close(case["predictions"][-1], prediction)
                    assert case["splits"] == splits
    evaluation, calibration = report["evaluation"], report["calibration"]
    assert len(evaluation) + len(calibration) + len(exclusions) == 148
    for metric in report["metrics"]:
        method = metric["method"]
        early = sorted(abs(case["predictions"][method] - case["observed"]) for case in calibration)
        late = [abs(case["predictions"][method] - case["observed"]) for case in evaluation]
        radius = early[min(len(early), math.ceil(0.9 * (len(early) + 1))) - 1]
        close(metric["range_half_width"], radius)
        close(metric["mean_absolute_error"], statistics.mean(late))
        close(metric["calibration_mae"], statistics.mean(early))
        assert metric["covered"] == sum(error <= radius + 1e-10 for error in late)
    for comparison in report["comparisons"]:
        reference = comparison["reference"]
        difference = statistics.mean(abs(case["predictions"][-1] - case["observed"])
                                     - abs(case["predictions"][reference] - case["observed"]) for case in evaluation)
        close(comparison["mean_difference"], difference)
    print(json.dumps({
        "recipe": report["recipe"], "input_sha256": report["input_sha256"],
        "sources": report["sources"], "calibration": len(calibration), "evaluation": len(evaluation),
        "excluded": len(exclusions), "metrics": report["metrics"], "comparisons": report["comparisons"],
        "retrospective_pass": report["retrospective_pass"],
        "march_to_june_2020": [{key: case[key] for key in ("origin", "observed", "predictions")}
                               for case in evaluation if "2020-03-01" <= case["origin"] <= "2020-06-01"],
    }, indent=2))


if __name__ == "__main__":
    main()
