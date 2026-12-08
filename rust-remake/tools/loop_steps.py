"""量 dosgolem trace 中不等硬體的迴圈，每輪的指令數。

讀 `sf-rust-trace/1` 的同步點行 `S <序號> <site> <what> <指令數> ...`。
一段迴圈從第一個 `--site` 同步點開始，到下一個 `--until` 同步點結束；計算段內相鄰兩個
`--site` 的指令數差。給 `--prev` 時，只算緊接在該同步點之後的 `--site`（同一個同步點
也用在別的流程時用來分開）。

- 回合開場（預設）：`--site 15CFD --until 15D9F`
- 收場（倒地、勝利姿態）：`--site 136AF --until 13963`
- 單打結算加分：`--site 118BE --prev 13E5C --until 1A2A1`

用法：python loop_steps.py [--site S] [--until U] [--prev P] <trace.txt>...
"""

import argparse
import statistics


def loops(path, site, until, prev):
    syncs = []
    with open(path, encoding="utf-8") as f:
        for line in f:
            if not line.startswith("S "):
                continue
            p = line.split()
            syncs.append((int(p[2], 16), int(p[4])))
    runs = []
    cur = None
    for i, (s, step) in enumerate(syncs):
        if s == site and (prev is None or (i > 0 and syncs[i - 1][0] == prev)):
            if cur is None:
                cur = [step]
            else:
                cur.append(step)
        elif s == until and cur is not None:
            runs.append((cur, step))
            cur = None
    return runs


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--site", default="15CFD")
    ap.add_argument("--until", default="15D9F")
    ap.add_argument("--prev")
    ap.add_argument("traces", nargs="+")
    a = ap.parse_args()
    site, until = int(a.site, 16), int(a.until, 16)
    prev = int(a.prev, 16) if a.prev else None
    per_frame = []
    counts = []
    for path in a.traces:
        for frames, end in loops(path, site, until, prev):
            diffs = [b - x for x, b in zip(frames, frames[1:])]
            counts.append(len(frames))
            if not diffs:
                continue
            per_frame.extend(diffs)
            print(
                f"{path}: {len(frames)} 輪，相鄰差 最小 {min(diffs)} 中位 {int(statistics.median(diffs))} 最大 {max(diffs)}，"
                f"第一輪到 {until:X}h {end - frames[0]} 道指令"
            )
    if per_frame:
        print(
            f"{len(counts)} 段，每段 {min(counts)}–{max(counts)} 輪；全部 {len(per_frame)} 個相鄰差：最小 {min(per_frame)}，"
            f"中位 {int(statistics.median(per_frame))}，最大 {max(per_frame)}"
        )


if __name__ == "__main__":
    main()
