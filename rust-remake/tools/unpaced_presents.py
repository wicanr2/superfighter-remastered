"""找 dosgolem trace 中「兩次送顯示（13E5Ch）之間沒有任何等待」的畫格。

桌面版的速度全由同步點的等待決定（`re/sites.json` 的 `what`：wait_retrace、wait_tick、
frame_wait 與忙碌輪詢）。兩次送顯示之間若沒有經過這些點，桌面版會在一瞬間送出兩格。
這裡依兩次送顯示之間第一個同步點分組，列出各組的畫格數。

用法：python unpaced_presents.py <trace.txt>...
"""

import collections
import json
import sys

PRESENT = 0x13E5C
WAITS = {"wait_retrace", "wait_tick", "frame_wait", "joystick_wait", "pause_wait", "ending_wait", "name_entry", "table_wait"}


def main():
    sites = json.load(open("rust-remake/re/sites.json", encoding="utf-8"))
    what = {int(s["site"], 16): s["what"] for s in sites["sync"]}
    groups = collections.Counter()
    paced = 0
    for path in sys.argv[1:]:
        between = None
        with open(path, encoding="utf-8") as f:
            for line in f:
                if not line.startswith("S "):
                    continue
                site = int(line.split()[2], 16)
                if site == PRESENT:
                    if between is not None:
                        if any(what.get(s) in WAITS for s in between):
                            paced += 1
                        else:
                            first = next((s for s in between), None)
                            key = f"{first:X}h {what.get(first, '?')}" if first is not None else "（相鄰）"
                            groups[key] += 1
                    between = []
                elif between is not None:
                    between.append(site)
    print(f"有等待的送顯示間隔 {paced}")
    for k, n in groups.most_common():
        print(f"沒有等待 {n:6d}：之後第一個同步點 {k}")


if __name__ == "__main__":
    main()
