"""收集 Rust 版發行包的第三方授權（規格 053 F）。只在 Docker 的 Rust 映像內執行。

用法：licenses.py 輸出目錄
以 `cargo metadata --filter-platform` 取三個發行目標實際會編進 sf-desktop 的 crate（工作區自己的
crate 除外），複製各 crate 原始碼附帶的 LICENSE／COPYING／NOTICE 檔。`vendor/` 下改過的 crate
另附 vendor/README.md（上游來源與改動說明）。沒有附檔的 crate 只記
Cargo.toml 的授權表示式與作者，再附同一表示式中的標準條款全文（取自其他 crate 附帶的檔案）。
另收 Rust 標準函式庫、mingw-w64 執行期（Windows 版靜態連結）、內嵌字型與 SoundFont 的授權。
輸出目錄必須不存在；結果清單寫在 sources.json。
"""
import hashlib
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
WORKSPACE = ROOT / "rust-remake"
VENDOR = WORKSPACE / "vendor"
TARGETS = ["x86_64-unknown-linux-gnu", "x86_64-pc-windows-gnu", "x86_64-apple-darwin", "aarch64-apple-darwin"]
PATTERNS = ("LICENSE*", "LICENCE*", "COPYING*", "NOTICE*", "UNLICENSE*", "COPYRIGHT*")


def sha(p):
    return hashlib.sha256(Path(p).read_bytes()).hexdigest()


def used_packages(target):
    """sf-desktop 在 `target` 上的正常（非 dev、非 build）依賴閉包。"""
    raw = subprocess.check_output(
        ["cargo", "metadata", "--format-version", "1", "--offline", "--locked", "--filter-platform", target],
        cwd=WORKSPACE)
    meta = json.loads(raw)
    by_id = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    root = next(p["id"] for p in meta["packages"] if p["name"] == "sf-desktop")
    seen, stack = set(), [root]
    while stack:
        i = stack.pop()
        if i in seen:
            continue
        seen.add(i)
        for d in nodes[i]["deps"]:
            if any(k["kind"] in (None, "normal") for k in d["dep_kinds"]):
                stack.append(d["pkg"])
    members = set(meta["workspace_members"])
    return [by_id[i] for i in seen if i not in members]


def main():
    out = Path(sys.argv[1])
    assert not out.exists(), out
    (out / "crates").mkdir(parents=True)
    packages = {}
    for t in TARGETS:
        for p in used_packages(t):
            packages.setdefault(p["id"], dict(p, targets=[]))["targets"].append(t)
    records, bare = [], []
    texts = {}
    for p in sorted(packages.values(), key=lambda p: (p["name"], p["version"])):
        d = Path(p["manifest_path"]).parent
        found = []
        for pattern in PATTERNS:
            for f in sorted(d.glob(pattern)):
                if not f.is_file():
                    continue
                name = f"{p['name']}-{p['version']}__{f.name}"
                shutil.copyfile(f, out / "crates" / name)
                found.append({"file": "crates/" + name, "sha256": sha(f)})
                up = f.name.upper()
                for spdx, key in (("Apache-2.0", "APACHE"), ("MIT", "MIT"), ("BSL-1.0", "BOOST"), ("Zlib", "ZLIB")):
                    if key in up and spdx not in texts:
                        texts[spdx] = f
        source = p.get("source")
        if source is None:
            # 本專案改過的 crate：上游取自 crates.io，改動說明一併附上（Apache-2.0 第 4 條）。
            assert d.parent == VENDOR, f"{p['name']} 不是 crates.io 也不在 vendor/：{d}"
            source = f"crates.io {p['name']} {p['version']}, modified in rust-remake/vendor/{d.name}"
            name = f"{p['name']}-{p['version']}__MODIFICATIONS.md"
            shutil.copyfile(VENDOR / "README.md", out / "crates" / name)
            found.append({"file": "crates/" + name, "sha256": sha(VENDOR / "README.md")})
        rec = {"name": p["name"], "version": p["version"], "license": p.get("license"),
               "authors": p.get("authors", []), "source": source, "targets": sorted(p["targets"]),
               "files": found}
        if not found:
            bare.append(rec)
        records.append(rec)
    # 沒附條款檔的 crate：附上表示式中各授權的標準全文。
    needed = set()
    for r in bare:
        expr = (r["license"] or "").replace("(", " ").replace(")", " ").replace("/", " OR ")
        needed |= {w for w in expr.split() if w not in ("OR", "AND", "WITH")}
    standard = []
    for spdx in sorted(needed):
        src = texts.get(spdx)
        assert src, f"沒有 {spdx} 的條款全文可附：{[r['name'] for r in bare]}"
        name = f"standard/{spdx}.txt"
        (out / "standard").mkdir(exist_ok=True)
        shutil.copyfile(src, out / name)
        standard.append({"spdx": spdx, "file": name, "taken_from": str(src.relative_to(src.parents[1]))})
    for r in bare:
        name = f"crates/{r['name']}-{r['version']}__NOTICE-from-Cargo.toml.txt"
        (out / name).write_text(
            f"{r['name']} {r['version']}\n"
            f"Source: {r['source']}\n"
            f"License (Cargo.toml): {r['license']}\n"
            f"Authors (Cargo.toml): {', '.join(r['authors']) or '(not listed)'}\n\n"
            "The crate source does not include a license file. The full texts of the licenses named above\n"
            "are in the standard/ directory of these third-party notices.\n")
        r["files"].append({"file": name, "sha256": sha(out / name)})
    # Rust 標準函式庫。
    sysroot = Path(subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip())
    rust = []
    for f in sorted((sysroot / "share/doc/rust").glob("*")):
        if f.is_file() and f.name.upper().startswith(("LICENSE", "COPYRIGHT")):
            (out / "rust").mkdir(exist_ok=True)
            shutil.copyfile(f, out / "rust" / f.name)
            rust.append({"file": "rust/" + f.name, "sha256": sha(f)})
    assert rust, sysroot
    # mingw-w64 執行期與 GCC 執行期（Windows 版的啟動碼與 libgcc 靜態連結）。
    mingw = []
    for pkg in ("mingw-w64-common", "mingw-w64-x86-64-dev", "gcc-mingw-w64-x86-64", "gcc-mingw-w64-base"):
        f = Path("/usr/share/doc") / pkg / "copyright"
        if f.is_file():
            (out / "mingw-w64").mkdir(exist_ok=True)
            shutil.copyfile(f, out / "mingw-w64" / f"{pkg}-copyright")
            mingw.append({"file": f"mingw-w64/{pkg}-copyright", "sha256": sha(f)})
    assert mingw, "找不到 mingw-w64 的版權檔"
    extra = [("NotoSansCJKtc-OFL.txt", ROOT / "internal/desktop/assets/OFL.txt")]
    sf = ROOT / "workplace/rust-remake/soundfont/copyright.txt"
    if sf.is_file():
        extra.append(("FluidR3_GM-copyright.txt", sf))
    for name, src in extra:
        shutil.copyfile(src, out / name)
    summary = {
        "targets": TARGETS,
        "rustc": subprocess.check_output(["rustc", "--version"], text=True).strip(),
        "crates": records,
        "crates_without_license_file": [f"{r['name']} {r['version']} ({r['license']})" for r in bare],
        "standard_texts": standard,
        "rust_std": rust,
        "mingw_w64": mingw,
        "other": [{"file": n, "sha256": sha(s)} for n, s in extra],
    }
    (out / "sources.json").write_text(json.dumps(summary, ensure_ascii=False, indent=2) + "\n")
    print(json.dumps({"crates": len(records), "without_file": len(bare), "standard": [s["spdx"] for s in standard],
                      "rust_std": len(rust), "mingw": len(mingw)}, ensure_ascii=False))


if __name__ == "__main__":
    main()
