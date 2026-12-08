"""比對同一同步點兩端存下的比較域，列出不同的連續區段。

dosgolem 端：tools/oracle/run.sh trace_rec <輸出> -dump-at N，產生 dump-N-<域>.bin。
Rust 端：sf-replay <原版> <trace> --dump-at N <同一輸出目錄>，產生 rust-N-<域>.bin。
用法：python diff_dump.py <輸出目錄> <N>
每段列線性位址、DS 位移（落在 DS 64 KiB 內時）與 IDA 位址（落在程式段時）。
"""
import sys
from pathlib import Path

DS_LIN = 0xBFA0
CODE_END = 0xBFA0  # seg000、seg001 的 runtime 線性範圍上限
IDA_DELTA = 0xE470


def domain(path):
    spans = {}
    for line in Path(path).read_text(encoding="utf-8").splitlines():
        f = line.split("#")[0].split()
        if len(f) == 4 and f[0] == "include":
            spans[f[3]] = int(f[1], 16)
    return spans


def where(lin):
    out = ["%05X" % lin]
    if DS_LIN <= lin < DS_LIN + 0x10000:
        out.append("ds:%04X" % (lin - DS_LIN))
    if lin < CODE_END:
        out.append("IDA %05X" % (lin + IDA_DELTA))
    return " ".join(out)


def main():
    out, seq = Path(sys.argv[1]), sys.argv[2]
    bases = domain(Path(__file__).resolve().parent.parent / "re" / "compare-domain.txt")
    bases["dac"] = None
    total = 0
    for name, base in bases.items():
        a, b = out / f"dump-{seq}-{name}.bin", out / f"rust-{seq}-{name}.bin"
        if not a.exists() or not b.exists():
            print(f"{name}：缺檔")
            continue
        x, y = a.read_bytes(), b.read_bytes()
        if len(x) != len(y):
            print(f"{name}：長度不同 {len(x)} {len(y)}")
            continue
        runs = []
        for i in range(len(x)):
            if x[i] != y[i]:
                if runs and runs[-1][1] == i - 1:
                    runs[-1][1] = i
                else:
                    runs.append([i, i])
        total += len(runs)
        print(f"{name}：{len(runs)} 段不同")
        for s, e in runs[:60]:
            loc = where(base + s) if base is not None else "DAC %d" % s
            print(f"  {loc} 長 {e - s + 1} 原版 {x[s:e + 1][:16].hex()} Rust {y[s:e + 1][:16].hex()}")
    sys.exit(1 if total else 0)


main()
