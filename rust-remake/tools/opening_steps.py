"""量 dosgolem trace 中回合開場（15CFDh）每格的指令數。

讀 `sf-rust-trace/1` 的同步點行 `S <序號> <site> <what> <指令數> ...`，
找出連續的 15CFDh 同步點，計算相鄰兩格的指令數差，以及整段開場
（第一個 15CFDh 到下一個 15D9Fh 對戰格）的指令數。
用法：python opening_steps.py <trace.txt>...
"""

import statistics
import sys

OPENING = 0x15CFD
BATTLE = 0x15D9F


def openings(path):
    syncs = []
    with open(path, encoding="utf-8") as f:
        for line in f:
            if not line.startswith("S "):
                continue
            p = line.split()
            syncs.append((int(p[2], 16), int(p[4])))
    runs = []
    cur = None
    for site, step in syncs:
        if site == OPENING:
            if cur is None:
                cur = [step]
            else:
                cur.append(step)
        elif site == BATTLE and cur is not None:
            runs.append((cur, step))
            cur = None
    return runs


def main():
    per_frame = []
    for path in sys.argv[1:]:
        for frames, battle in openings(path):
            diffs = [b - a for a, b in zip(frames, frames[1:])]
            per_frame.extend(diffs)
            print(
                f"{path}: 開場 {len(frames)} 格，相鄰差 最小 {min(diffs)} 中位 {int(statistics.median(diffs))} 最大 {max(diffs)}，"
                f"第一格到對戰格 {battle - frames[0]} 道指令"
            )
    if per_frame:
        print(f"全部 {len(per_frame)} 個相鄰差：最小 {min(per_frame)}，中位 {int(statistics.median(per_frame))}，最大 {max(per_frame)}")


if __name__ == "__main__":
    main()
