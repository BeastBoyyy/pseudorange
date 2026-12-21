"""Make the snapshot accuracy and integrity ROC plots from measured CSVs."""

import csv
from pathlib import Path

import matplotlib.pyplot as plt

RESULTS = Path(__file__).resolve().parent / "results"


def rows(name):
    with (RESULTS / name).open(newline="", encoding="utf-8-sig") as source:
        return list(csv.DictReader(source))


def plot_snapshot():
    snapshot = rows("snapshot.csv")
    fig, ax = plt.subplots(figsize=(7.7, 4.4), layout="constrained")
    for name, label in [
        ("recorded", "Recorded IQ"),
        ("synthetic-motion", "Synthetic moving receiver"),
    ]:
        selected = [row for row in snapshot if row["case"] == name]
        fixes = [row for row in selected if row["status"] == "fix"]
        ax.plot(
            [int(row["snapshot_ms"]) for row in fixes],
            [float(row["error_3d_m"]) for row in fixes],
            marker="o", linewidth=2, label=label,
        )
        for row in selected:
            if row["status"] != "fix":
                ax.annotate(
                    "No fix", (int(row["snapshot_ms"]), 0.98),
                    xycoords=("data", "axes fraction"), va="top", ha="center",
                )
    ax.set(xlabel="Snapshot length (ms)", ylabel="3D position error (m)")
    ax.set_xticks([2, 4, 8, 12, 20])
    ax.grid(alpha=0.25)
    ax.legend()
    fig.savefig(RESULTS / "snapshot.png", dpi=180)
    plt.close(fig)


def plot_integrity():
    data = rows("integrity-roc.csv")
    fig, ax = plt.subplots(figsize=(7.7, 4.4), layout="constrained")
    for scenario in sorted({row["scenario"] for row in data}):
        points = sorted(
            (
                (float(row["false_alarm_rate"]), float(row["detection_rate"]))
                for row in data if row["scenario"] == scenario
            ),
            key=lambda pair: (pair[0], pair[1]),
        )
        ax.plot(*zip(*points), linewidth=2, label=scenario.replace("_", " "))
    ax.set(xlabel="False alarm rate", ylabel="Detection rate", xlim=(-0.02, 1.02), ylim=(-0.02, 1.02))
    ax.grid(alpha=0.25)
    ax.legend()
    fig.savefig(RESULTS / "integrity-roc.png", dpi=180)
    plt.close(fig)


if __name__ == "__main__":
    plot_snapshot()
    if (RESULTS / "integrity-roc.csv").exists():
        plot_integrity()
