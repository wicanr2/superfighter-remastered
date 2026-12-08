"""檢查 rust-remake/worklist.json：verify 為真代表仍未完成。

有條目判為「可能已完成」時 exit 1，提醒把它移出清單。只掃產品程式碼，跳過測試檔。
用法（容器內，專案掛 /project）：python -I /project/rust-remake/tools/worklist.py
"""
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
EXTS = {".rs", ".go", ".py", ".sh", ".toml", ".json"}


def product_files(paths):
    for raw in paths:
        p = ROOT / raw
        files = [p] if p.is_file() else sorted(p.rglob("*")) if p.is_dir() else []
        for f in files:
            if not f.is_file() or f.suffix not in EXTS:
                continue
            if "_test." in f.name or f.name.startswith("test_") or "/tests/" in f.as_posix():
                continue
            yield f


def still_open(v):
    kind = v["kind"]
    if kind == "manual":
        return True, "manual"
    if kind in ("present", "absent"):
        rx = re.compile(v["pattern"])
        hit = [str(f.relative_to(ROOT)) for f in product_files(v["paths"]) if rx.search(f.read_text(errors="replace"))]
        found = bool(hit)
        return (found if kind == "present" else not found), ",".join(hit[:3]) or "無命中"
    if kind == "json_len":
        p = ROOT / v["path"]
        if not p.is_file():
            return True, "檔案不存在"
        n = len(json.loads(p.read_text())[v["field"]])
        return n <= v["max"], f"長度 {n}"
    raise SystemExit(f"未知 verify kind：{kind}")


def main():
    data = json.loads((ROOT / "rust-remake/worklist.json").read_text())
    done = []
    for item in data["items"]:
        open_, why = still_open(item["verify"])
        mark = "未完成" if open_ else "可能已完成"
        print(f"{mark:6} {item['id']:28} {item['verify']['kind']:8} {why}")
        if not open_:
            done.append(item["id"])
    if done:
        print("請確認後移出清單：" + ", ".join(done))
        sys.exit(1)


main()
