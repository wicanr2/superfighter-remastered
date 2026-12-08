"""把 dist 建置的三個二進位複製到發行目錄並寫建置收據。由 build.sh 在 Rust 映像內呼叫。

收據 build.json：版號、Git 提交與 rust-remake 工作樹是否有未提交變更、rustc 版本，以及各二進位的
目標、大小、SHA-256 與連結檢查（Linux 的動態函式庫與最高 GLIBC 版本、Windows 匯入的 DLL、
macOS 的靜態檢查結果）。
"""
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

WORK = Path("/work")
ROOT = Path("/project")
WINDOWS_SYSTEM = {"KERNEL32.DLL", "USER32.DLL", "GDI32.DLL", "ADVAPI32.DLL", "SHELL32.DLL", "OLE32.DLL",
                  "OLEAUT32.DLL", "WS2_32.DLL", "NTDLL.DLL", "BCRYPT.DLL", "USERENV.DLL", "COMCTL32.DLL",
                  "DWMAPI.DLL", "IMM32.DLL", "UXTHEME.DLL", "WINMM.DLL", "HID.DLL", "SETUPAPI.DLL",
                  "XINPUT1_4.DLL", "CFGMGR32.DLL", "SHLWAPI.DLL", "PROPSYS.DLL", "MSVCRT.DLL",
                  "API-MS-WIN-CORE-SYNCH-L1-2-0.DLL", "BCRYPTPRIMITIVES.DLL", "COMBASE.DLL", "WINDOWS.GAMING.INPUT.DLL",
                  "API-MS-WIN-CORE-WINRT-L1-1-0.DLL", "API-MS-WIN-CORE-WINRT-STRING-L1-1-0.DLL", "AVRT.DLL", "MMDEVAPI.DLL",
                  "WINTRUST.DLL", "CRYPT32.DLL", "VERSION.DLL", "DINPUT8.DLL", "DXGI.DLL", "D3D11.DLL", "OPENGL32.DLL",
                  "RPCRT4.DLL", "API-MS-WIN-CORE-WINRT-ERROR-L1-1-0.DLL"}
LINUX_ALLOWED = {"libasound.so.2", "libudev.so.1", "libc.so.6", "libm.so.6", "libgcc_s.so.1", "libdl.so.2",
                 "libpthread.so.0", "ld-linux-x86-64.so.2", "librt.so.1"}


def sha(p):
    return hashlib.sha256(Path(p).read_bytes()).hexdigest()


def out(*cmd):
    return subprocess.check_output(cmd, text=True)


def main():
    dest = Path(sys.argv[1])
    version = (ROOT / "rust-remake/VERSION").read_text().strip()
    assert re.fullmatch(r"v\.[0-9]+\.[0-9]+\.[0-9]+-[0-9]{8}", version), version
    assert dest.name == version and not dest.exists(), dest
    items = [
        ("linux-x86_64", "x86_64-unknown-linux-gnu", WORK / "target/dist/sf-desktop", "sf-desktop"),
        ("windows-x86_64", "x86_64-pc-windows-gnu", WORK / "target/x86_64-pc-windows-gnu/dist/sf-desktop.exe", "sf-desktop.exe"),
        ("macos-universal", "x86_64-apple-darwin+aarch64-apple-darwin", WORK / "desktop-build/macos-dist/sf-desktop", "sf-desktop"),
    ]
    binaries = []
    dest.mkdir(parents=True)
    for platform, target, src, name in items:
        assert src.is_file(), src
        (dest / platform).mkdir()
        shutil.copyfile(src, dest / platform / name)
        (dest / platform / name).chmod(0o755)
        rec = {"platform": platform, "target": target, "file": f"{platform}/{name}",
               "bytes": src.stat().st_size, "sha256": sha(src)}
        if platform.startswith("linux"):
            needed = re.findall(r"NEEDED\s+(\S+)", out("objdump", "-p", str(src)))
            glibc = sorted({tuple(int(x) for x in v.split(".")) for v in re.findall(r"GLIBC_([0-9.]+)", out("objdump", "-T", str(src)))})
            rec["needed"] = needed
            rec["max_glibc"] = ".".join(map(str, glibc[-1]))
            assert set(needed) <= LINUX_ALLOWED, needed
        elif platform.startswith("windows"):
            dlls = re.findall(r"DLL Name: (\S+)", out("x86_64-w64-mingw32-objdump", "-p", str(src)))
            rec["imports"] = dlls
            extra = [d for d in dlls if d.upper() not in WINDOWS_SYSTEM]
            assert not extra, f"非系統 DLL：{extra}"
        else:
            check = (WORK / "desktop-build/macos-dist/check.txt").read_text()
            assert "靜態檢查通過" in check and sha(src) in check, check
            rec["static_check"] = check.splitlines()
        binaries.append(rec)
    receipt = {
        "version": version,
        "profile": "dist",
        "commit": os.environ["SF_COMMIT"],
        "uncommitted_paths": int(os.environ["SF_DIRTY"]),
        "rustc": out("rustc", "--version").strip(),
        "binaries": binaries,
    }
    (dest / "build.json").write_text(json.dumps(receipt, ensure_ascii=False, indent=2) + "\n")
    print(json.dumps({"version": version, "binaries": [(b["platform"], b["bytes"]) for b in binaries],
                      "commit": receipt["commit"][:12], "uncommitted_paths": receipt["uncommitted_paths"]},
                     ensure_ascii=False))


if __name__ == "__main__":
    main()
