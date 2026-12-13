"""Summarize FlowState Desktop task creation events from local JSON Lines."""

import argparse
from collections import Counter, deque
from datetime import datetime, timedelta
import json
from pathlib import Path
from statistics import median

WINDOW = timedelta(minutes=5)
SLO_PERCENT = 95


def load_events(path):
    events = []
    with path.open(encoding="utf-8") as source:
        for line in source:
            row = json.loads(line)
            if row["component"] != "desktop.tasks" or row["operation"] != "create_task":
                continue
            row["time"] = datetime.fromisoformat(row["timestamp"].replace("Z", "+00:00"))
            events.append(row)
    if not events:
        raise ValueError("The journal contains no create_task events.")
    if len({event["operation_id"] for event in events}) != len(events):
        raise ValueError("The journal contains duplicate create_task operation IDs.")
    return events


def metrics(events):
    successful = [event for event in events if event["outcome"] == "success"]
    errors = len(events) - len(successful)
    codes = Counter(
        event["storage_code"] or event["error_code"]
        for event in events if event["outcome"] == "error"
    )
    percentage = 100 * len(successful) / len(events)
    return {
        "attempts": len(events),
        "errors": errors,
        "success_percent": round(percentage, 2),
        "successful_median_ms": median(event["duration_ms"] for event in successful) if successful else None,
        "error_median_ms": median(event["duration_ms"] for event in events if event["outcome"] == "error") if errors else None,
        "error_codes": dict(codes),
        "slo_met": percentage >= SLO_PERCENT,
    }


def first_warning(events, predicate):
    recent = deque()
    for event in sorted(events, key=lambda row: row["time"]):
        while recent and event["time"] - recent[0]["time"] > WINDOW:
            recent.popleft()
        if predicate(event):
            recent.append(event)
            if len(recent) >= 3:
                return event["timestamp"]
    return None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("journal", type=Path)
    parser.add_argument("--experiment", action="store_true", help="split the 10/3/10 lab run")
    args = parser.parse_args()
    events = load_events(args.journal)
    result = {
        "slo_percent": SLO_PERCENT,
        "start_utc": min(events, key=lambda event: event["time"])["timestamp"],
        "end_utc": max(events, key=lambda event: event["time"])["timestamp"],
        "total": metrics(events),
        "first_critical_3_errors_5m_utc": first_warning(
            events, lambda event: event["outcome"] == "error"
        ),
        "first_warning_3_slow_successes_5m_utc": first_warning(
            events, lambda event: event["outcome"] == "success" and event["duration_ms"] > 1000
        ),
    }
    if args.experiment:
        if len(events) != 23:
            parser.error("--experiment expects exactly 23 creation events")
        result["phases"] = {
            "before": metrics(events[:10]),
            "during": metrics(events[10:13]),
            "after": metrics(events[13:]),
        }
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
