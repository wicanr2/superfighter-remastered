"""Xvfb 內啟動 sf-desktop，以 XTest 鍵盤事件走正常玩家路徑並截圖。只在 Docker 內執行。

用法：gui_smoke.py BINARY ORIG OUT [--wine]
--wine 以 Wine 執行 Windows 版（不能代替 Windows 真機驗收）。
步驟：開機到標題截圖；閒置進展示對戰截圖；按任一鍵中止展示回標題；左鍵選「離開」、Enter，
程式以 0 結束。另核對原版目錄雜湊不變、存檔目錄在啟動時建立。
"""
import hashlib, json, os, struct, subprocess, sys, time, zlib
from pathlib import Path

binary, orig, out = Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3])
wine = "--wine" in sys.argv[4:]
out.mkdir(parents=True, exist_ok=True)
env = dict(os.environ, DISPLAY=":91")
if wine:
    # Wine 只在自己擁有的目錄建立前綴。
    for d in ("/tmp/wineprefix", "/tmp/home"):
        os.makedirs(d, exist_ok=True)
    env.update(WINEPREFIX="/tmp/wineprefix", HOME="/tmp/home", WINEDEBUG="-all", WINEDLLOVERRIDES="mscoree,mshtml=")
log = []


def note(s):
    log.append(f"{time.monotonic() - t0:7.2f} {s}")
    print(log[-1], flush=True)


def tree_hash(d):
    h = hashlib.sha256()
    for p in sorted(d.rglob("*")):
        if p.is_file():
            h.update(str(p.relative_to(d)).encode() + b"\0" + p.read_bytes())
    return h.hexdigest()


def xdo(*a):
    return subprocess.run(["xdotool", *a], env=env, capture_output=True, text=True, timeout=10).stdout.strip()


def shot(name):
    """xwd 根視窗截圖，取 960×720 視窗區轉 PNG，回傳不同顏色數。"""
    raw = subprocess.run(["xwd", "-root", "-silent"], env=env, capture_output=True, timeout=10).stdout
    f = struct.unpack(">25I", raw[:100])
    hsize, w, h, bpp, bpl, ncolors = f[0], f[4], f[5], f[11], f[12], f[19]
    assert bpp in (24, 32) and f[7] == 0, (bpp, f[7])  # LSBFirst：每點 B、G、R（32 位元另有一個填充 byte）
    step = bpp // 8
    data = raw[hsize + ncolors * 12:]
    geo = xdo("getwindowgeometry", "--shell", win)
    g = dict(line.split("=") for line in geo.splitlines())
    x0, y0, ww, wh = int(g["X"]), int(g["Y"]), int(g["WIDTH"]), int(g["HEIGHT"])
    rows, colours = [], set()
    for y in range(y0, y0 + wh):
        line = data[y * bpl + x0 * step:y * bpl + (x0 + ww) * step]
        row = bytearray()
        for i in range(0, len(line), step):
            b, gr, r = line[i], line[i + 1], line[i + 2]
            row += bytes((r, gr, b))
            colours.add((r, gr, b))
        rows.append(b"\0" + bytes(row))
    png = b"\x89PNG\r\n\x1a\n"
    def chunk(t, d):
        return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
    png += chunk(b"IHDR", struct.pack(">IIBBBBB", ww, wh, 8, 2, 0, 0, 0))
    png += chunk(b"IDAT", zlib.compress(b"".join(rows), 6)) + chunk(b"IEND", b"")
    (out / f"{name}.png").write_bytes(png)
    note(f"截圖 {name}：{ww}×{wh}，{len(colours)} 色")
    global last_rows
    last_rows = [r[1:] for r in rows]
    return len(colours), (ww, wh)


def hp_bars():
    """960×720 視窗中 1P 生命條區（畫面 x 20–140、y 12–18）亮黃點的比例。"""
    hit = total = 0
    for y in range(int(12 * 3.6), int(18 * 3.6)):
        row = last_rows[y]
        for x in range(20 * 3, 140 * 3):
            r, g, b = row[3 * x:3 * x + 3]
            total += 1
            hit += r > 200 and g > 200 and b < 160
    return hit / total


t0 = time.monotonic()
before = tree_hash(orig)
save = Path("/tmp/sf-save")
xvfb = subprocess.Popen(["Xvfb", ":91", "-screen", "0", "1280x1024x24", "-nolisten", "tcp"], stderr=subprocess.DEVNULL)
game = None
result = {"checks": []}
try:
    time.sleep(1)
    if wine:
        subprocess.run(["wineboot", "-i"], env=env, capture_output=True, timeout=180)
        subprocess.run(["wineserver", "-w"], env=env, capture_output=True, timeout=180)
        note("Wine 前綴建立")
        cmd = ["wine", str(binary), "Z:" + str(orig).replace("/", "\\"), "Z:" + str(save).replace("/", "\\")]
    else:
        cmd = [str(binary), str(orig), str(save)]
    game = subprocess.Popen(cmd, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    win = ""
    # xdotool 的正規式在 C locale 比不到中文，列出全部視窗再核對名稱。
    for _ in range(300):
        found = [w for w in xdo("search", "--name", ".").splitlines() if xdo("getwindowname", w) == "快打至尊"]
        if found:
            win = found[0]
            break
        time.sleep(0.1)
    assert win, "視窗沒有出現"
    note(f"視窗 {win}")
    xdo("windowfocus", "--sync", win)
    assert save.is_dir(), "存檔目錄沒有建立"
    result["checks"].append("視窗出現，存檔目錄建立")
    time.sleep(3)
    n, size = shot("title")
    assert hp_bars() < 0.1, "標題畫面誤判為對戰"
    assert size == (960, 720), size
    assert n > 16, "標題畫面顏色太少"
    result["checks"].append(f"標題畫面 {n} 色、視窗 960×720")
    # 標題閒置後進入展示對戰（虛擬時鐘量得標題後約 28 秒開始）；畫面出現前是黑畫面。
    deadline = time.monotonic() + 60
    n = 0
    bars = 0.0
    while bars < 0.5 and time.monotonic() < deadline:
        time.sleep(2)
        n, _ = shot("demo")
        bars = hp_bars()
    assert bars >= 0.5, "展示對戰沒有出現"
    result["checks"].append(f"閒置後展示對戰 {n} 色，1P 生命條亮黃 {bars:.0%}")
    xdo("key", "space")
    time.sleep(4)
    n, _ = shot("title-again")
    assert hp_bars() < 0.1, "按鍵後仍在對戰"
    result["checks"].append("按鍵中止展示回到標題")
    xdo("key", "Left")
    time.sleep(0.5)
    shot("quit-selected")
    xdo("key", "Return")
    code = game.wait(timeout=15)
    stdout, stderr = game.communicate()
    note(f"結束碼 {code}；stdout {stdout.strip()!r}；stderr {stderr.strip()!r}")
    assert code == 0, (code, stderr)
    result["checks"].append("左鍵選離開、Enter 後以 0 結束")
    assert tree_hash(orig) == before, "原版目錄改變"
    result["checks"].append("原版目錄雜湊不變")
    result["ok"] = True
except Exception as e:
    result["ok"] = False
    result["error"] = repr(e)
    if game and game.poll() is not None:
        o, er = game.communicate()
        result["game_exit"] = game.returncode
        result["game_output"] = (o + er)[-2000:]
        print(result["game_exit"], result["game_output"], flush=True)
    raise
finally:
    if game and game.poll() is None:
        game.kill()
    if wine:
        subprocess.run(["wineserver", "-k"], env=env, capture_output=True, timeout=30)
    xvfb.terminate()
    result["log"] = log
    result["wine"] = wine
    result["binary_sha256"] = hashlib.sha256(binary.read_bytes()).hexdigest()
    result["orig_tree_sha256"] = before
    (out / "result.json").write_text(json.dumps(result, ensure_ascii=False, indent=1) + "\n")
