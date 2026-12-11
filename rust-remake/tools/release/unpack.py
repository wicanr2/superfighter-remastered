"""解開發行包到全新目錄，保留 ZIP 中的執行權限位元，並核對每個檔案與包內 manifest.json 相同。

用法：unpack.py dist-all/<版號> 輸出目錄
輸出：<輸出目錄>/<patch|full-local>/<包頂層目錄>/...，另寫 unpacked.json。
Android 的 APK 不在這裡解開，由 package.py audit 稽核、模擬器安裝測試（規格 056 A5）。
"""
import hashlib
import json
import sys
import zipfile
from pathlib import Path


def main():
    dist, out = Path(sys.argv[1]), Path(sys.argv[2])
    sums = json.loads((dist / "SHA256SUMS.json").read_text())
    report = []
    for record in sums["files"]:
        if record["file"].endswith(".apk"):
            continue
        archive = dist / record["file"]
        assert hashlib.sha256(archive.read_bytes()).hexdigest() == record["sha256"], record["file"]
        dest = out / record["kind"]
        dest.mkdir(parents=True, exist_ok=True)
        with zipfile.ZipFile(archive) as z:
            for info in z.infolist():
                target = dest / info.filename
                assert dest.resolve() in target.resolve().parents, info.filename
                assert not target.exists(), info.filename
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(z.read(info))
                mode = (info.external_attr >> 16) & 0o777
                if mode:
                    target.chmod(mode)
        top = dest / Path(z.namelist()[0]).parts[0]
        manifest = json.loads((top / "manifest.json").read_text())
        files = {str(p.relative_to(top)) for p in top.rglob("*") if p.is_file()} - {"manifest.json"}
        assert files == set(manifest["files"]), sorted(files ^ set(manifest["files"]))[:5]
        for name, item in manifest["files"].items():
            assert hashlib.sha256((top / name).read_bytes()).hexdigest() == item["sha256"], name
        report.append({"file": record["file"], "top": str(top.relative_to(out)), "files": len(files)})
    (out / "unpacked.json").write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(report))


if __name__ == "__main__":
    main()
