"""Regenerate the sparse timing and positioning figure using measured rows."""
import csv
import math
from pathlib import Path

import matplotlib.pyplot as plt
from matplotlib.ticker import MaxNLocator

DATA = Path(__file__).resolve().parent / "results"


def load(name):
    with (DATA / name).open(encoding="utf-8-sig", newline="") as src:
        return list(csv.DictReader(src))


def real_error(row, prefix):
    return math.dist([float(row[f"{prefix}{c}_m"]) for c in "xyz"],
                     [4840402, -312932, 4128949])


def main():
    data = [r for r in load("bursts.csv") if r["dataset"] == "recorded"]
    summary = load("clock-summary.csv")
    dark, muted, teal, amber, violet = "#142c40", "#53677b", "#007d7a", "#bc571e", "#6d5cb4"
    plt.rcParams.update({"font.size": 10, "text.color": dark, "axes.labelcolor": muted,
                         "xtick.color": muted, "ytick.color": muted})
    fig, (a, b) = plt.subplots(1, 2, figsize=(11.2, 4.35), gridspec_kw={"width_ratios": [1.6, 1]})
    fig.subplots_adjust(wspace=.35, left=.068, right=.975, top=.79, bottom=.24)
    fig.text(.067, .91, "GPS from brief samples", fontsize=17, weight="bold")
    fig.text(.068, .845, "Real recording  /  3D error against antenna reference", fontsize=11)
    fig.text(.669, .845, "Ambiguous scores before the tie check", fontsize=10)
    for ax in (a, b):
        ax.spines[:].set_visible(False)
        ax.set_axisbelow(True)
        ax.tick_params(length=0, pad=6)
    a.grid(axis="y", color="#dbe4eb")
    for prefix, name, color in [("raw_", "Local code only", amber),
                                ("free_", "Doppler smoothed", violet),
                                ("", "Smoothed + timing probes", teal)]:
        a.plot([float(r["sample"]) / 4e6 for r in data],
               [real_error(r, prefix) for r in data], color=color, lw=1.9, marker="o",
               ms=4, label=name)
    a.set(xlabel="Time in capture (s)", ylabel="Metres", ylim=(0, None), xlim=(-.2, 14.2))
    a.legend(loc="upper center", bbox_to_anchor=(.5, -.24), frameon=False, ncol=3,
             fontsize=8.5, handlelength=1.4, columnspacing=1.2)
    labels = ["Recorded", "Moving", "Equator", "Tokyo", "Sydney"]
    for plan, name, y, color in [("synchronous", "5.0 ms spacing", -.16, amber),
                                  ("staggered", "4.9 ms spacing", .16, teal)]:
        rows = [r for r in summary if r["plan"] == plan]
        for i, row in enumerate(rows):
            tied = int(row["tied"])
            b.plot(tied, i+y, "o", ms=6, color=color, label=name if not i else None)
            b.text(tied+.16, i+y, f"{tied}/{row['proposals']}", va="center", color=color, fontsize=9)
    b.set_yticks(range(len(labels)), labels)
    b.set(xlim=(-.2, 6.1), ylim=(4.5, -.5))
    b.xaxis.set_major_locator(MaxNLocator(integer=True))
    b.grid(axis="x", color="#dbe4eb")
    b.legend(loc="upper center", bbox_to_anchor=(.5, -.24), ncol=2, frameon=False,
             fontsize=8.5, handlelength=1, columnspacing=1.2)
    fig.savefig(DATA / "burst-study.png", dpi=180)


if __name__ == "__main__":
    main()
