#!/usr/bin/env python3
"""從 IDA 清單印出函式或位址範圍，並在同一列附上位址索引的語意。

    python3 dump_func.py INVENTORY ADDRESSES sub_15D16
    python3 dump_func.py INVENTORY ADDRESSES 0x15d16 0x10793
    python3 dump_func.py INVENTORY ADDRESSES --range 0x1829e 0x182ce
    python3 dump_func.py INVENTORY ADDRESSES --callers 0x15d9f
    python3 dump_func.py INVENTORY ADDRESSES --grep "2509h|int +33h"

每列格式：IDA 線性位址、runtime CS:IP、原始 bytes、原指令、索引附註。
DS 偏移以 seg002 起點換算；索引裡未達「已證實」的語意加上警示符號。
只讀 IDA 匯出與受版控的索引，不改任何來源。
"""
import json
import re
import sys

RUNTIME_CODE_SEGMENT = 0x01B9
IMAGE_BASE = 0x10000


def load(inventory_path, addresses_path):
    inv = json.load(open(inventory_path, encoding="utf-8"))
    idx = json.load(open(addresses_path, encoding="utf-8"))
    dseg = next(s for s in inv["segments"] if s["name"] == idx["data_segment"]["ida_segment"])
    return inv, idx, dseg["start"]


def runtime_cs_ip(ea, inv):
    seg = next(s for s in inv["segments"] if s["start"] <= ea < s["end"])
    cs = RUNTIME_CODE_SEGMENT + (seg["para_base"] - IMAGE_BASE // 16)
    return "%04X:%04X" % (cs, ea - seg["para_base"] * 16)


def index_maps(idx):
    by_ds = {}
    for e in idx["ds"]:
        by_ds[e["offset"]] = e
    by_lin = {e["linear"]: e for e in idx.get("code", [])}
    return by_ds, by_lin


def describe_ds(off, by_ds):
    # 找涵蓋 off 的欄位（含陣列）
    best = None
    for start, e in by_ds.items():
        size = e.get("size", 1) * e.get("count", 1)
        if start <= off < start + size:
            best = e
            break
    if not best:
        return None
    mark = "" if best["level"] == "已證實" else "⚠"
    rel = off - best["offset"]
    suffix = "" if rel == 0 else "+%Xh" % rel
    return "%s%s%s〔%s〕" % (mark, best["name"], suffix, best["level"])


def annotate(ins, inv, by_ds, by_lin, dseg):
    notes = []
    for r in ins["refs_from"]:
        to = r["to"]
        if r["code"]:
            e = by_lin.get(to)
            if e:
                mark = "" if e["level"] == "已證實" else "⚠"
                notes.append("→%s%s〔%s〕" % (mark, e["name"], e["level"]))
        elif dseg <= to < dseg + 0x10000:
            d = describe_ds(to - dseg, by_ds)
            notes.append("ds:%04Xh %s" % (to - dseg, d or ""))
    # 直接 xref 不涵蓋的立即數或位移，也試著換成 DS 欄位
    for op in ins["ops"]:
        if op["type"] in ("o_displ", "o_mem") and not ins["refs_from"]:
            off = op["addr"] & 0xFFFF
            d = describe_ds(off, by_ds)
            if d:
                notes.append("ds?:%04Xh %s" % (off, d))
    return "  ; " + " | ".join(notes) if notes else ""


def print_instructions(items, inv, by_ds, by_lin, dseg):
    for ins in items:
        line = "%05X %s  %-14s %s" % (ins["ea"], runtime_cs_ip(ins["ea"], inv), ins["bytes"][:14], ins["text"])
        print(line + annotate(ins, inv, by_ds, by_lin, dseg))


def find_function(inv, key):
    if not re.fullmatch(r"(0x)?[0-9A-Fa-f]+", key):
        for f in inv["functions"]:
            if f["name"] == key:
                return f
    ea = int(key, 16)
    for f in inv["functions"]:
        if f["start"] <= ea < f["end"]:
            return f
    return None


def main(argv):
    inv, idx, dseg = load(argv[1], argv[2])
    by_ds, by_lin = index_maps(idx)
    args = argv[3:]
    if args[:1] == ["--range"]:
        lo, hi = int(args[1], 16), int(args[2], 16)
        items = [i for f in inv["functions"] for i in f["instructions"] if lo <= i["ea"] < hi]
        items += [i for i in inv["orphan_code"] if lo <= i["ea"] < hi]
        print_instructions(sorted(items, key=lambda i: i["ea"]), inv, by_ds, by_lin, dseg)
        return
    if args[:1] == ["--grep"]:
        pat = re.compile(args[1], re.I)
        items = [(i, f["name"]) for f in inv["functions"] for i in f["instructions"]]
        items += [(i, "orphan") for i in inv["orphan_code"]]
        for i, name in sorted(items, key=lambda t: t[0]["ea"]):
            if pat.search(i["text"]) or pat.search(i["bytes"]):
                print("%05X in %-10s %-14s %s" % (i["ea"], name, i["bytes"][:14], i["text"]))
        return
    if args[:1] == ["--callers"]:
        ea = int(args[1], 16)
        for f in inv["functions"]:
            for i in f["instructions"]:
                if any(r["to"] == ea and r["code"] for r in i["refs_from"]):
                    print("%05X in %s  %s" % (i["ea"], f["name"], i["text"]))
        return
    for key in args:
        f = find_function(inv, key)
        if not f:
            print("找不到函式：", key)
            continue
        e = by_lin.get(f["start"])
        head = "== %s %05X..%05X runtime %s" % (f["name"], f["start"], f["end"], runtime_cs_ip(f["start"], inv))
        if e:
            head += "  %s〔%s〕 %s" % (e["name"], e["level"], e.get("evidence", ""))
        print(head)
        callers = sorted({c["func"] for c in f["callers"] if c["func"] is not None})
        print("   callers:", " ".join("%05X" % c for c in callers) or "-")
        print("   callees:", " ".join("%05X" % c for c in f["callees"]) or "-")
        print_instructions(f["instructions"], inv, by_ds, by_lin, dseg)


if __name__ == "__main__":
    main(sys.argv)
