"""macOS 包的靜態檢查（Linux 上不能執行 macOS 程式）。

用法：macos_check.py 解開的目錄 輸出.json
核對兩種包的 .app 結構、Info.plist、二進位與建置收據相同、fat 檔頭含 x86_64 與 arm64、
arm64 有 LC_CODE_SIGNATURE（沒有簽章會被系統拒絕執行；x86_64 只記錄）、最低系統版本，以及
Resources 中的 HD 素材、SoundFont 與（full-local）125 個原版檔。不代表在 Mac 上能玩。
"""
import hashlib
import json
import plistlib
import struct
import sys
from pathlib import Path

APP = "Superfighter Rust.app"
CPU = {0x01000007: "x86_64", 0x0100000C: "arm64"}
LC_CODE_SIGNATURE, LC_BUILD_VERSION = 0x1D, 0x32


def slice_info(data):
    magic, = struct.unpack_from("<I", data, 0)
    assert magic == 0xFEEDFACF, hex(magic)
    _, cputype, _, _, ncmds, _, _, _ = struct.unpack_from("<IiiIIIII", data, 0)
    off, signed, minos = 32, False, None
    for _ in range(ncmds):
        cmd, size = struct.unpack_from("<II", data, off)
        if cmd == LC_CODE_SIGNATURE:
            signed = True
        if cmd == LC_BUILD_VERSION:
            _, _, _, v, _ = struct.unpack_from("<IIIII", data, off)
            minos = f"{v >> 16}.{(v >> 8) & 0xFF}"
        off += size
    return CPU.get(cputype & 0xFFFFFFFF, hex(cputype)), signed, minos


def main():
    root, out = Path(sys.argv[1]), Path(sys.argv[2])
    version = (Path("/project/rust-remake/VERSION")).read_text().strip()
    build = json.loads((Path("/work/release-bin") / version / "build.json").read_text())
    expected = next(b["sha256"] for b in build["binaries"] if b["platform"] == "macos-universal")
    originals = json.loads(Path("/project/internal/gamefiles/source-manifest.json").read_text())
    result = {"version": version, "packages": [], "limits": "static checks only; not run on macOS; unsigned bundle"}
    for kind in ("patch", "full-local"):
        top = root / kind / f"Superfighter-Rust-{version}-macos-universal"
        contents = top / APP / "Contents"
        plist = plistlib.loads((contents / "Info.plist").read_bytes())
        assert plist["CFBundleExecutable"] == "sf-desktop" and plist["SuperfighterReleaseVersion"] == version, plist
        assert plist["CFBundleShortVersionString"] == version[2:].split("-")[0]
        exe = contents / "MacOS/sf-desktop"
        data = exe.read_bytes()
        assert hashlib.sha256(data).hexdigest() == expected
        assert exe.stat().st_mode & 0o111
        magic, n = struct.unpack_from(">II", data, 0)
        assert magic == 0xCAFEBABE, hex(magic)
        slices = []
        for i in range(n):
            cputype, _, offset, size, _ = struct.unpack_from(">iiIII", data, 8 + 20 * i)
            arch, signed, minos = slice_info(data[offset:offset + size])
            assert CPU[cputype & 0xFFFFFFFF] == arch
            # ld64 只替 arm64 自動加臨時簽章；Apple Silicon 拒絕執行沒有簽章的 arm64，x86_64 沒有這個限制。
            assert signed or arch == "x86_64", f"{arch} 沒有 LC_CODE_SIGNATURE"
            slices.append({"arch": arch, "code_signature": signed, "minos": minos})
        assert sorted(s["arch"] for s in slices) == ["arm64", "x86_64"], slices
        res = contents / "Resources"
        assert (res / "assets/hd/characters/manifest.json").is_file() and (res / "assets/hd/screens.json").is_file()
        assert (res / "FluidR3_GM.sf2").is_file()
        orig = res / "original"
        if kind == "full-local":
            for r in originals:
                assert hashlib.sha256((orig / r["name"]).read_bytes()).hexdigest() == r["sha256"], r["name"]
        else:
            assert not orig.exists()
        result["packages"].append({"kind": kind, "slices": slices, "info_plist": {k: plist[k] for k in sorted(plist)},
                                   "original_files": len(originals) if kind == "full-local" else 0})
    out.write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n")
    print(json.dumps({"macos": [(p["kind"], p["slices"]) for p in result["packages"]]}, ensure_ascii=False))


if __name__ == "__main__":
    main()
