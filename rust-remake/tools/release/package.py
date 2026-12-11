"""Rust 版三平台發行包（規格 053 F、規格 036 的公開與本機隔離）。只在 Docker 的 Rust 映像內執行。

用法：package.py licenses|packages|android|audit
掛載：專案唯讀 /project、workplace/rust-remake 可寫 /work、原版目錄唯讀 /orig、dist-all 可寫 /dist。

- licenses：收集第三方授權到 /work/release-licenses/<版號>（見 licenses.py）。
- packages：以 /work/release-bin/<版號> 的建置收據與二進位，建 Linux x86_64、Windows x86_64、
  macOS universal 各兩包：engine（不含原版資料，可散布）與 full-local（另含 125 個原版檔，只留本機）。
  兩種包都附 HD 素材（Rust 版讀到的檔案）、FluidR3_GM SoundFont、RRSAL-1.0 與第三方授權。
  輸出 /dist/<版號>/{patch,full-local,smoke}、SHA256SUMS.json 與 patch/release-manifest.json。
- android：把 /work/android/<版號> 的 engine 與 full-local APK 加進 /dist/<版號>/，更新 SHA256SUMS.json
  與 release-manifest.json（規格 056 A5）。在 sf-rust-android 映像內執行，由 tools/android/build.sh release 呼叫。
- audit：重新核對每個 ZIP 的清單、逐檔 SHA-256、版號與授權，公開包不得含原版檔的 SHA 或原版副檔名。
  有 APK 時另核對套件資訊與簽章，要在 sf-rust-android 映像內執行（有 aapt2、apksigner）。
"""
import datetime
import hashlib
import json
import plistlib
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

ROOT = Path("/project")
WORK = Path("/work")
ORIG = Path("/orig")
DIST = Path("/dist")
APP = "Superfighter Rust.app"
ORIGINAL_SUFFIXES = {".DAT", ".FIG", ".XBB", ".XGB", ".XLP", ".CPM", ".COL", ".MUS", ".PPM", ".PAH", ".COM",
                     ".IDX", ".RGB", ".CFG", ".BAT", ".OGG", ".WAV", ".MID", ".MIDI"}


def sha(p):
    return hashlib.sha256(Path(p).read_bytes()).hexdigest()


def version():
    v = (ROOT / "rust-remake/VERSION").read_text().strip()
    assert re.fullmatch(r"v\.[0-9]+\.[0-9]+\.[0-9]+-[0-9]{8}", v), v
    return v


def readme(v, local, platform):
    if platform.startswith("macos"):
        run = f"開啟 {APP}。未簽章：第一次請在 Finder 按右鍵選「打開」，或在終端機執行\n  xattr -dr com.apple.quarantine \"{APP}\""
        place = ("~/Library/Application Support/superfighter-rust/original\n"
                 f"（也可以放進 {APP}/Contents/Resources/original）")
        save = "~/Library/Application Support/superfighter-rust"
    elif platform.startswith("windows"):
        run = "執行 sf-desktop.exe。"
        place = "sf-desktop.exe 旁邊的 original 資料夾，或 %APPDATA%\\superfighter-rust\\original"
        save = "%APPDATA%\\superfighter-rust"
    else:
        run = "執行 ./sf-desktop。需要 X11 或 Wayland 桌面、ALSA（libasound.so.2）、libudev.so.1，glibc 2.35 以上。"
        place = "sf-desktop 旁邊的 original 資料夾，或 ~/.local/share/superfighter-rust/original"
        save = "~/.local/share/superfighter-rust（有 XDG_DATA_HOME 時在其下）"
    data = ("本包只供本機保存，已含已驗證的原版資料（125 個檔案）。不得上傳或重新散布。"
            if local else
            "本包不含原版遊戲。請把自己的《快打至尊》原版檔案（SF.EXE、SF.COM 等 125 個檔案；jsdos 檔是 ZIP，先解開）\n"
            f"放進：\n  {place}\n啟動時逐檔核對大小與 SHA-256；缺檔或版本不同時，視窗會列出原因，不啟動遊戲。")
    return f"""快打至尊 Rust 重寫版 {v}
平台：{platform}

{data}

啟動：{run}
命令列：sf-desktop [--training] [--hd-on] [--hd=HD 素材目錄] [原版目錄] [存檔目錄]；--version 印出版號。
存檔與設定：{save}（排行榜 FIGHT.CFG 與 settings.json）。原版目錄只讀，不回寫。

這是以 IDA Pro 逆向 SF.EXE 後用 Rust 重寫的版本，不經 DOS 模擬器。遊戲規則、角色、AI 與流程
逐同步點與 dosgolem 對拍原版相符（規格 051），包括單打難度 0、1、2 的通關與八段角色結局；
其中 2、3、4、6、7 號的結局以鎖血、一擊倒地的通關輔助錄製，桌面版沒有這個開關（規格 055）。

操作（與 Go 版同格式的 settings.json，可在 F10 面板重綁）：
P1：QWE／A D／ZXC 八方向，Tab 拳，左 Shift 腳；斬的四招快捷為主鍵盤 1／2／3／4。
P2：數字鍵盤 789／4 6／123，Enter 拳，右 Shift 腳；斬的四招快捷為主鍵盤 7／8／9／0。
手把：標準配置的方向與按鈕，R1／R2／L1／L2 對應四格快捷；F10 面板指派兩支手把。
F10 設定面板（F8 換頁，Tab／方向鍵選欄位，Enter 重綁，Delete 清空，Esc 取消），變更立即存檔。
Esc 或手把 Start：對戰中暫停；視窗失焦也暫停。F9：練習模式（雙方鎖滿血、停止倒數、電腦中立）。
F11：全螢幕。F12：切換原貌與 HD（預設原貌，--hd-on 啟動即開）。

HD：對戰的十一景背景、十一名角色、特效、柔邊陰影、介面、回合與勝負字樣，以及標題、選角、
結果報紙與接關換成高解析繪製。每個畫格先以原版檔案核對，不認得的畫格、色盤漸變或缺件時整格
保留原貌。HD 只讀遊戲狀態，切換不影響遊戲。
聲音：音樂是原版 MIDI 以 FluidR3_GM SoundFont 即時合成（不是原機音源），語音與音效是原版
四位元 PCM。SoundFont 放在程式旁；缺少時只有語音與音效。

目前限制：
- 快速出招只開已驗證的斬四招；其他角色的四格可以設定，不會出招。
- 實體手把與各平台真機的速度、聲音待人工驗證。
- Windows 版只在 Wine 中啟動過，不等於 Windows 真機。macOS 版只做檔案結構檢查，未在 Mac 上執行、未簽章。

授權：自有程式與文件為 RRSAL-1.0，完整條款見 LICENSE。第三方元件（Rust crate、Rust 標準函式庫、
mingw-w64、Noto Sans CJK TC、FluidR3_GM）的條款見 licenses/。本條款不涵蓋原版資料與角色、場景等原作權利。
儲存庫：https://github.com/wicanr2/superfighter-remastered
"""


def archive_tree(source, target, v):
    date = datetime.datetime.strptime(v[-8:], "%Y%m%d")
    with zipfile.ZipFile(target, "x", compression=zipfile.ZIP_DEFLATED, compresslevel=6) as z:
        for p in sorted(source.rglob("*")):
            if not p.is_file():
                continue
            info = zipfile.ZipInfo(source.name + "/" + p.relative_to(source).as_posix(), (date.year, date.month, date.day, 0, 0, 0))
            info.create_system = 3
            info.external_attr = (stat.S_IFREG | stat.S_IMODE(p.stat().st_mode)) << 16
            info.compress_type = zipfile.ZIP_DEFLATED
            z.writestr(info, p.read_bytes())


def hd_files():
    """Rust 版讀到的 HD 素材：角色清單與圖集、畫面清單與圖、十一景背景。回傳 {相對路徑: SHA-256}。"""
    art = ROOT / "assets/hd"
    files = {"characters/manifest.json": sha(art / "characters/manifest.json"), "screens.json": sha(art / "screens.json")}
    chars = json.loads((art / "characters/manifest.json").read_text())
    for row in chars["atlases"]:
        files["characters/" + row["file"]] = row["sha256"]
    for row in json.loads((art / "screens.json").read_text())["images"]:
        files[row["file"]] = row["sha256"]
    for row in json.loads((ROOT / "internal/hd/background-sources.json").read_text()):
        files[row["image_file"]] = row["image_sha256"]
    for rel, digest in files.items():
        assert not Path(rel).is_absolute() and ".." not in Path(rel).parts, rel
        assert sha(art / rel) == digest, rel
    return files


def packages(v):
    out = DIST / v
    assert not out.exists(), out
    build = json.loads((WORK / "release-bin" / v / "build.json").read_text())
    assert build["version"] == v
    licenses = WORK / "release-licenses" / v
    assert (licenses / "sources.json").is_file(), licenses
    originals = json.loads((ROOT / "internal/gamefiles/source-manifest.json").read_text())
    for r in originals:
        assert (ORIG / r["name"]).stat().st_size == r["bytes"] and sha(ORIG / r["name"]) == r["sha256"], r["name"]
    soundfont = WORK / "soundfont/FluidR3_GM.sf2"
    assert soundfont.is_file()
    art = hd_files()
    for kind in ("patch", "full-local", "smoke"):
        (out / kind).mkdir(parents=True)
    records = []
    for b in build["binaries"]:
        binary = WORK / "release-bin" / v / b["file"]
        assert sha(binary) == b["sha256"], b["file"]
        platform = b["platform"]
        for local in (False, True):
            kind = "full-local" if local else "patch"
            top = f"Superfighter-Rust-{v}-{platform}"
            with tempfile.TemporaryDirectory(prefix="rust-release-", dir=WORK) as tmp:
                base = Path(tmp) / top
                base.mkdir()
                if platform.startswith("macos"):
                    contents = base / APP / "Contents"
                    payload, exe = contents / "Resources", contents / "MacOS/sf-desktop"
                    exe.parent.mkdir(parents=True)
                    payload.mkdir(parents=True)
                    short = v[2:].split("-")[0]
                    plist = {"CFBundleName": "Superfighter Rust", "CFBundleDisplayName": "快打至尊 Rust",
                             "CFBundleIdentifier": "io.github.wicanr2.superfighter-rust", "CFBundleExecutable": "sf-desktop",
                             "CFBundlePackageType": "APPL", "CFBundleShortVersionString": short, "CFBundleVersion": short,
                             "CFBundleGetInfoString": v, "SuperfighterReleaseVersion": v,
                             "LSMinimumSystemVersion": "11.0", "NSHighResolutionCapable": True}
                    (contents / "Info.plist").write_bytes(plistlib.dumps(plist))
                else:
                    payload, exe = base, base / Path(b["file"]).name
                shutil.copyfile(binary, exe)
                exe.chmod(0o755)
                for rel in art:
                    t = payload / "assets/hd" / rel
                    t.parent.mkdir(parents=True, exist_ok=True)
                    shutil.copyfile(ROOT / "assets/hd" / rel, t)
                shutil.copyfile(soundfont, payload / "FluidR3_GM.sf2")
                if local:
                    (payload / "original").mkdir()
                    for r in originals:
                        shutil.copyfile(ORIG / r["name"], payload / "original" / r["name"])
                shutil.copyfile(ROOT / "LICENSE", base / "LICENSE")
                shutil.copytree(licenses, base / "licenses")
                (base / "README-zh-TW.txt").write_text(readme(v, local, platform), encoding="utf-8-sig")
                (base / "VERSION").write_text(v + "\n")
                inventory = {str(f.relative_to(base)): {"sha256": sha(f), "bytes": f.stat().st_size}
                             for f in sorted(base.rglob("*")) if f.is_file()}
                manifest = {"version": v, "platform": platform, "kind": kind, "original_game_included": local,
                            "binary": str(exe.relative_to(base)), "binary_sha256": b["sha256"], "commit": build["commit"],
                            "build_receipt_sha256": sha(WORK / "release-bin" / v / "build.json"),
                            "hd_files": len(art), "files": inventory,
                            "rights": "local only with original game" if local else "engine, generated HD art and SoundFont; user supplies original data"}
                (base / "manifest.json").write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n")
                archive = out / kind / f"{top}-{'full-local' if local else 'engine'}.zip"
                archive_tree(base, archive, v)
            records.append({"file": str(archive.relative_to(out)), "sha256": sha(archive), "bytes": archive.stat().st_size,
                            "kind": kind, "platform": platform})
            print(json.dumps(records[-1]), flush=True)
    (out / "SHA256SUMS.json").write_text(json.dumps({"version": v, "files": records}, indent=2) + "\n")
    public = {"version": v, "original_game_included": False, "files": [r for r in records if r["kind"] == "patch"],
              "video_published": False,
              "limits": "Rust core; HD for battle, title, selection, result and continue screens; Jaan quick moves only; "
                        "Wine and macOS static checks only, no real-machine verification"}
    (out / "patch/release-manifest.json").write_text(json.dumps(public, indent=2) + "\n")
    shutil.copyfile(WORK / "release-bin" / v / "build.json", out / "smoke/build.json")


APK_KINDS = (("engine", "patch"), ("full-local", "full-local"))
PACKAGE = "io.github.wicanr2.superfighter"


def android(v):
    """把 Android 的 engine 與 full-local APK 加進 dist-all/<版號>/（規格 056 A5）。在 sf-rust-android 映像內執行。

    兩個 APK 要與桌面包同一個提交建置、沒有未提交變更，只含 arm64-v8a。收據放 smoke/。"""
    out = DIST / v
    sums = json.loads((out / "SHA256SUMS.json").read_text())
    assert sums["version"] == v
    assert not any(r["file"].endswith(".apk") for r in sums["files"]), "已加過 Android"
    build = json.loads((WORK / "release-bin" / v / "build.json").read_text())
    for kind, folder in APK_KINDS:
        src = WORK / "android" / v / kind
        receipt = json.loads((src / "receipt.json").read_text())
        assert receipt["version"] == v and receipt["kind"] == kind and receipt["abis"] == ["arm64-v8a"], receipt
        assert receipt["commit"] == build["commit"] and receipt["uncommitted_paths"] == 0, (receipt["commit"], build["commit"])
        assert receipt["licenses"] and receipt["soundfont"], receipt
        apk = src / receipt["apk"]
        assert sha(apk) == receipt["apk_sha256"], apk
        name = f"Superfighter-Rust-{v}-android-arm64-{kind}.apk"
        target = out / folder / name
        assert not target.exists(), target
        shutil.copyfile(apk, target)
        shutil.copyfile(src / "receipt.json", out / "smoke" / f"android-arm64-{kind}-receipt.json")
        sums["files"].append({"file": f"{folder}/{name}", "sha256": sha(target), "bytes": target.stat().st_size,
                              "kind": folder, "platform": "android-arm64"})
        print(json.dumps(sums["files"][-1]), flush=True)
    (out / "SHA256SUMS.json").write_text(json.dumps(sums, indent=2) + "\n")
    public = json.loads((out / "patch/release-manifest.json").read_text())
    public["files"] = [r for r in sums["files"] if r["kind"] == "patch"]
    public["limits"] += "; Android arm64 APK signed with a local debug key, tested only in an x86_64 emulator"
    (out / "patch/release-manifest.json").write_text(json.dumps(public, indent=2) + "\n")


def audit_apk(v, out, record, protected, count):
    """重讀一個 APK：路徑、只含 arm64-v8a、版號、授權、SoundFont、HD 清單與逐檔雜湊、原版檔的有無、套件資訊與簽章。"""
    archive = out / record["file"]
    with zipfile.ZipFile(archive) as z:
        assert z.testzip() is None
        names = [n for n in z.namelist() if not n.endswith("/")]
        assert len(names) == len(set(names))
        assert all(not n.startswith("/") and ".." not in Path(n).parts for n in names)
        libs = [n for n in names if n.startswith("lib/")]
        assert libs == ["lib/arm64-v8a/libsf_android.so"], libs
        assert z.read("assets/VERSION").decode().strip() == v
        assert hashlib.sha256(z.read("assets/LICENSE")).hexdigest() == sha(ROOT / "LICENSE")
        lic = json.loads(z.read("assets/licenses/sources.json"))
        assert lic["kind"] == "android" and lic["targets"] == ["aarch64-linux-android"] and lic["android_ndk"], lic["targets"]
        assert all(f"assets/licenses/{f['file']}" in names for c in lic["crates"] for f in c["files"])
        assert "assets/FluidR3_GM.sf2" in names
        hd = [line.split("  ", 1) for line in z.read("assets/hd-files.txt").decode().splitlines() if line]
        assert {"assets/hd/" + rel for _, rel in hd} == {n for n in names if n.startswith("assets/hd/")}
        originals_in = 0
        for n in names:
            digest = hashlib.sha256(z.read(n)).hexdigest()
            inside_original = n.startswith("assets/original/")
            if record["kind"] == "patch":
                assert digest not in protected and not inside_original, n
                assert Path(n).suffix.upper() not in ORIGINAL_SUFFIXES, n
            elif inside_original:
                assert digest in protected, n
                originals_in += 1
        for digest, rel in hd:
            assert hashlib.sha256(z.read("assets/hd/" + rel)).hexdigest() == digest, rel
        if record["kind"] == "full-local":
            assert originals_in == count, originals_in
    first = subprocess.check_output(["aapt2", "dump", "badging", str(archive)], text=True).splitlines()[0]
    assert f"name='{PACKAGE}'" in first and f"versionName='{v}'" in first, first
    signer = subprocess.check_output(["apksigner", "verify", "--print-certs", str(archive)], text=True)
    return {"file": record["file"], "entries": len(names), "original_files": originals_in, "hd_files": len(hd),
            "package": first, "signer": [line for line in signer.splitlines() if "SHA-256" in line], "verified": True}


def audit(v):
    out = DIST / v
    originals = json.loads((ROOT / "internal/gamefiles/source-manifest.json").read_text())
    protected = {r["sha256"] for r in originals}
    result = []
    for record in json.loads((out / "SHA256SUMS.json").read_text())["files"]:
        archive = out / record["file"]
        assert sha(archive) == record["sha256"], record["file"]
        if record["file"].endswith(".apk"):
            result.append(audit_apk(v, out, record, protected, len(originals)))
            continue
        with zipfile.ZipFile(archive) as z:
            assert z.testzip() is None
            names = z.namelist()
            assert len(names) == len(set(names))
            assert all(not n.startswith("/") and ".." not in Path(n).parts for n in names)
            manifest_name = next(n for n in names if n.count("/") == 1 and n.endswith("/manifest.json"))
            prefix = manifest_name.removesuffix("manifest.json")
            m = json.loads(z.read(manifest_name))
            assert m["version"] == v and m["platform"] == record["platform"] and m["kind"] == record["kind"]
            assert set(names) == {prefix + n for n in m["files"]} | {manifest_name}
            originals_in = 0
            for name, item in m["files"].items():
                data = z.read(prefix + name)
                digest = hashlib.sha256(data).hexdigest()
                assert digest == item["sha256"] and len(data) == item["bytes"], name
                inside_original = "original" in Path(name).parts
                if record["kind"] == "patch":
                    assert digest not in protected, (record["file"], name)
                    assert not inside_original, name
                    assert Path(name).suffix.upper() not in ORIGINAL_SUFFIXES, name
                    assert Path(name).suffix.upper() != ".EXE" or name == m["binary"], name
                elif inside_original:
                    assert digest in protected, name
                    originals_in += 1
            assert z.read(prefix + "VERSION").decode().strip() == v
            assert z.read(prefix + "README-zh-TW.txt").startswith(b"\xef\xbb\xbf")
            assert "LICENSE" in m["files"] and "licenses/sources.json" in m["files"]
            assert z.read(prefix + m["binary"]) and hashlib.sha256(z.read(prefix + m["binary"])).hexdigest() == m["binary_sha256"]
            exe_mode = (z.getinfo(prefix + m["binary"]).external_attr >> 16) & 0o777
            assert exe_mode & 0o111, oct(exe_mode)
            assert any(n.endswith("FluidR3_GM.sf2") for n in m["files"])
            assert sum("assets/hd/" in n for n in m["files"]) == m["hd_files"]
            if record["kind"] == "full-local":
                assert originals_in == len(originals), originals_in
            result.append({"file": record["file"], "entries": len(names), "original_files": originals_in, "verified": True})
    report = {"version": v, "packages": result, "public_original_data_excluded": True,
              "local_original_files_per_package": len(originals)}
    (out / "smoke/package-audit.json").write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(report))


def main():
    stage = sys.argv[1]
    v = version()
    if stage == "licenses":
        subprocess.check_call([sys.executable, "-I", str(ROOT / "rust-remake/tools/release/licenses.py"),
                               str(WORK / "release-licenses" / v)])
    elif stage == "packages":
        packages(v)
    elif stage == "android":
        android(v)
    elif stage == "audit":
        audit(v)
    else:
        raise SystemExit(f"不認得的階段：{stage}")


if __name__ == "__main__":
    main()
