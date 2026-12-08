"""Xvfb 內啟動 sf-desktop，以 XTest 鍵盤事件走正常玩家路徑並截圖。只在 Docker 內執行。

用法：gui_smoke.py BINARY ORIG OUT [--wine] [--audio SOUNDFONT] [--hd 素材目錄] [--packaged] [--expect-notice]
--wine 以 Wine 執行 Windows 版（不能代替 Windows 真機驗收）。
--hd 以 `--hd=目錄 --hd-on` 啟動；展示對戰中 HD 畫格的顏色應遠多於 256，F12 切回原貌後不超過 256。
--packaged 從解開的發行包啟動：不帶原版與存檔參數，程式自己找執行檔旁（macOS 為 .app 內）的
  original、assets/hd 與 SoundFont，存檔在使用者資料目錄；ORIG 給包內的 original 目錄（只用來核對雜湊）。
  搭配 `--hd auto` 只加 `--hd-on`，`--audio packaged` 錄音但不指定 SoundFont。
--expect-notice 沒有原版資料的發行包：應出現說明畫面，Esc 後以 2 結束，標準錯誤寫明找不到原版目錄。
--audio 啟動私有 PulseAudio null sink，遊戲經 ALSA 的 pulse 外掛輸出，以 parec 錄 monitor；
結束後量標題與展示對戰兩段的音量。錄到的是實際輸出，不能代替喇叭與人耳。
步驟：開機到標題截圖；閒置進展示對戰截圖；按任一鍵中止展示回標題；F9 開關練習並核對視窗標題；F10 面板兩頁截圖後 Esc 關閉；左鍵選「離開」、Enter，
程式以 0 結束。另核對原版目錄雜湊不變、存檔目錄在啟動時建立。
"""
import hashlib, json, os, struct, subprocess, sys, time, zlib
from pathlib import Path

binary, orig, out = Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3])
# 視窗標題是「快打至尊 版號」，版號取自 rust-remake/VERSION。
TITLE = "快打至尊 " + (Path(__file__).resolve().parents[2] / "VERSION").read_text().strip()
wine = "--wine" in sys.argv[4:]
soundfont = sys.argv[sys.argv.index("--audio") + 1] if "--audio" in sys.argv else None
hd = sys.argv[sys.argv.index("--hd") + 1] if "--hd" in sys.argv else None
packaged = "--packaged" in sys.argv[4:]
expect_notice = "--expect-notice" in sys.argv[4:]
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


RATE = 48000


def start_audio():
    """私有 PulseAudio：null sink「cap」為預設輸出，parec 把它的 monitor 錄成 16 位元立體聲。"""
    home, rt = Path("/tmp/home"), Path("/tmp/pulse-rt")
    home.mkdir(exist_ok=True)
    rt.mkdir(mode=0o700, exist_ok=True)
    (home / ".asoundrc").write_text("pcm.!default { type pulse }\nctl.!default { type pulse }\n")
    env.update(HOME=str(home), XDG_RUNTIME_DIR=str(rt))
    if soundfont != "packaged":
        env["SF_SOUNDFONT"] = soundfont
    pulse = subprocess.Popen(["pulseaudio", "-n", "--daemonize=no", "--exit-idle-time=-1", "--use-pid-file=no",
                              "-L", "module-native-protocol-unix",
                              "-L", f"module-null-sink sink_name=cap rate={RATE} channels=2"],
                             env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    for _ in range(100):
        if subprocess.run(["pactl", "info"], env=env, capture_output=True).returncode == 0:
            break
        time.sleep(0.1)
    subprocess.run(["pactl", "set-default-sink", "cap"], env=env, check=True, capture_output=True)
    rec = subprocess.Popen(["parec", "-d", "cap.monitor", "--format=s16le", f"--rate={RATE}", "--channels=2",
                            "--latency-msec=20"], env=env, stdout=open(out / "audio.raw", "wb"))
    note("PulseAudio 與錄音啟動")
    return pulse, rec, time.monotonic()


def audio_stats(raw, start, a, b):
    """錄音中 [a, b)（monotonic 秒）一段的 RMS 與峰值，滿刻度為 1。"""
    i, j = (max(0, int((x - start) * RATE)) * 4 for x in (a, b))
    seg = raw[i:j]
    n = len(seg) // 2
    if n == 0:
        return 0.0, 0.0
    v = struct.unpack(f"<{n}h", seg[:n * 2])
    return (sum(x * x for x in v) / n) ** 0.5 / 32768, max(abs(x) for x in v) / 32768


class NoticeDone(Exception):
    """說明畫面模式核對完畢，不走後面的玩家路徑。"""


t0 = time.monotonic()
before = tree_hash(orig)
save = Path("/tmp/sf-save")
xvfb = subprocess.Popen(["Xvfb", ":91", "-screen", "0", "1280x1024x24", "-nolisten", "tcp"], stderr=subprocess.DEVNULL)
game = None
pulse = rec = None
marks = {}
result = {"checks": []}
try:
    time.sleep(1)
    if soundfont:
        pulse, rec, rec_start = start_audio()
    if wine:
        subprocess.run(["wineboot", "-i"], env=env, capture_output=True, timeout=180)
        subprocess.run(["wineserver", "-w"], env=env, capture_output=True, timeout=180)
        note("Wine 前綴建立")
        if packaged:
            cmd = ["wine", str(binary)] + (["--hd-on"] if hd else [])
        else:
            cmd = ["wine", str(binary), "Z:" + str(orig).replace("/", "\\"), "Z:" + str(save).replace("/", "\\")]
            if hd:
                cmd[2:2] = ["--hd=Z:" + hd.replace("/", "\\"), "--hd-on"]
    elif packaged:
        # 存檔目錄用預設的使用者資料目錄。
        Path("/tmp/home").mkdir(exist_ok=True)
        env["HOME"] = "/tmp/home"
        env.pop("XDG_DATA_HOME", None)
        save = Path("/tmp/home/.local/share/superfighter-rust")
        cmd = [str(binary)] + (["--hd-on"] if hd else [])
    else:
        cmd = [str(binary), str(orig), str(save)]
        if hd:
            cmd[1:1] = ["--hd=" + hd, "--hd-on"]
    note(f"啟動 {cmd}")
    game = subprocess.Popen(cmd, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    win = ""
    # xdotool 的正規式在 C locale 比不到中文，列出全部視窗再核對名稱。
    for _ in range(300):
        found = [w for w in xdo("search", "--name", ".").splitlines() if xdo("getwindowname", w) == TITLE]
        if found:
            win = found[0]
            break
        time.sleep(0.1)
    assert win, "視窗沒有出現"
    note(f"視窗 {win}")
    xdo("windowfocus", "--sync", win)
    if wine and packaged:
        found_save = sorted(Path("/tmp/wineprefix/drive_c/users").glob("*/AppData/Roaming/superfighter-rust"))
        assert found_save, "Wine 的 APPDATA 下沒有存檔目錄"
        save = found_save[0]
    assert save.is_dir(), "存檔目錄沒有建立"
    result["checks"].append(f"視窗出現，存檔目錄 {save} 建立")
    if expect_notice:
        time.sleep(2)
        n, size = shot("notice")
        assert n > 8, "說明畫面沒有文字"
        assert game.poll() is None, "說明畫面自己關閉了"
        xdo("key", "Escape")
        code = game.wait(timeout=15)
        stdout, stderr = game.communicate()
        note(f"結束碼 {code}；stderr {stderr.strip()!r}")
        assert code == 2, (code, stderr)
        assert "找不到原版目錄" in stderr, stderr
        result["checks"].append(f"沒有原版資料：說明畫面 {n} 色，Esc 後以 2 結束，標準錯誤寫明找不到原版目錄")
        raise NoticeDone()
    time.sleep(3)
    n, size = shot("title")
    marks["title"] = time.monotonic()
    if soundfont:
        # PulseAudio 端看到的串流：緩衝延遲由 ALSA 的緩衝大小決定。
        info = subprocess.run(["pactl", "list", "sink-inputs"], env=env, capture_output=True, text=True).stdout
        (out / "sink-inputs.txt").write_text(info)
        result["sink_input"] = [l.strip() for l in info.splitlines()
                                if l.strip().startswith(("Buffer Latency", "Sink Latency", "Sample Specification", "Resample method"))]
        note(f"PulseAudio 串流：{result['sink_input']}")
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
    marks["demo"] = time.monotonic()
    time.sleep(3)
    result["checks"].append(f"閒置後展示對戰 {n} 色，1P 生命條亮黃 {bars:.0%}")
    if hd:
        # HD 載入與縮放在背景執行緒；原貌畫格最多 256 色，HD 畫格遠多於此。
        hd_colours = []
        for i in range(4):
            c, _ = shot(f"demo-hd-{i}")
            hd_colours.append(c)
            time.sleep(0.5)
        xdo("key", "F12")
        time.sleep(1)
        notice = xdo("getwindowname", win)
        off, _ = shot("demo-hd-off")
        xdo("key", "F12")
        time.sleep(1)
        again, _ = shot("demo-hd-again")
        note(f"HD 色數 {hd_colours}，F12 原貌 {off}，再開 {again}；視窗標題 {notice!r}")
        assert max(hd_colours) > 2000, "HD 開著時沒有 HD 畫格"
        assert off <= 256, "F12 後仍不是原貌"
        assert again > 2000, "再開 HD 後沒有 HD 畫格"
        assert "原貌呈現" in notice, notice
        result["hd"] = {"colours_on": hd_colours, "colours_off": off, "colours_again": again}
        result["checks"].append(f"HD 展示對戰最多 {max(hd_colours)} 色，F12 切回原貌 {off} 色，再開 {again} 色")
    marks["abort"] = time.monotonic()
    xdo("key", "space")
    time.sleep(4)
    n, _ = shot("title-again")
    assert hp_bars() < 0.1, "按鍵後仍在對戰"
    result["checks"].append("按鍵中止展示回到標題")
    # F9 開關練習：標題選單不是可操作回合，只顯示等待；再按一次關閉。提示在標題列留 3 秒。
    xdo("key", "F9")
    time.sleep(1)
    waiting = xdo("getwindowname", win)
    xdo("key", "F9")
    time.sleep(1)
    closed = xdo("getwindowname", win)
    time.sleep(3)
    restored = xdo("getwindowname", win)
    note(f"F9 視窗標題：{waiting!r} → {closed!r} → {restored!r}")
    assert waiting.startswith(TITLE + "（練習：等待可操作回合；練習已開啟"), waiting
    assert closed == TITLE + "（練習已關閉：恢復扣血、倒數及電腦操作。）", closed
    assert restored == TITLE, restored
    result["checks"].append("F9 開關練習，視窗標題顯示等待、關閉提示與恢復")
    # F10 設定面板：兩頁截圖，Esc 關閉。面板的按鍵不能進遊戲（標題選單的 Esc 會離開程式）。
    xdo("key", "F10")
    time.sleep(1)
    n_pads, _ = shot("panel-pads")
    xdo("key", "Down")
    time.sleep(0.3)
    xdo("key", "F8")
    time.sleep(1)
    n_keys, _ = shot("panel-keyboard")
    xdo("key", "Escape")
    time.sleep(1)
    shot("panel-closed")
    assert game.poll() is None, "面板的按鍵進了遊戲"
    assert hp_bars() < 0.1
    result["checks"].append(f"F10 面板兩頁 {n_pads}／{n_keys} 色，Esc 關閉後仍在標題")
    xdo("key", "Left")
    time.sleep(0.5)
    shot("quit-selected")
    xdo("key", "Return")
    try:
        code = game.wait(timeout=15)
    except subprocess.TimeoutExpired:
        # 沒有結束：記下各執行緒的名稱、狀態與核心等待點，供除錯。
        threads = []
        for t in sorted(Path(f"/proc/{game.pid}/task").iterdir()):
            stat = (t / "stat").read_text().rsplit(")", 1)[1].split()[0]
            threads.append(f"{t.name} {(t / 'comm').read_text().strip()} {stat} {(t / 'wchan').read_text().strip()}")
        result["threads"] = threads
        game.kill()
        o, er = game.communicate()
        result["game_output"] = (o + er)[-4000:]
        raise
    stdout, stderr = game.communicate()
    note(f"結束碼 {code}；stdout {stdout.strip()!r}；stderr {stderr.strip()!r}")
    assert code == 0, (code, stderr)
    result["checks"].append("左鍵選離開、Enter 後以 0 結束")
    if soundfont:
        assert "沒有聲音" not in stderr and "不發聲" not in stderr, stderr
        rec.terminate()
        rec.wait(timeout=10)
        raw = (out / "audio.raw").read_bytes()
        seconds = len(raw) / 4 / RATE
        wall = time.monotonic() - rec_start
        title = audio_stats(raw, rec_start, marks["title"] + 4, marks["title"] + 18)
        demo = audio_stats(raw, rec_start, marks["demo"] - 1, marks["abort"])
        v = struct.unpack(f"<{len(raw) // 2}h", raw[:len(raw) // 2 * 2])
        clipped = sum(1 for x in v if abs(x) >= 32767)
        result["audio"] = {"recorded_s": round(seconds, 2), "wall_s": round(wall, 2),
                           "title_rms": round(title[0], 4), "title_peak": round(title[1], 4),
                           "demo_rms": round(demo[0], 4), "demo_peak": round(demo[1], 4), "clipped": clipped}
        note(f"錄音 {seconds:.1f} s／經過 {wall:.1f} s；標題 RMS {title[0]:.4f}；展示對戰 RMS {demo[0]:.4f}；削波 {clipped}")
        assert title[0] > 0.01, "標題音樂幾乎沒有聲音"
        assert demo[0] > 0.01, "展示對戰幾乎沒有聲音"
        assert clipped == 0, "有削波"
        result["checks"].append(f"實際輸出：標題 RMS {title[0]:.3f}、展示對戰 RMS {demo[0]:.3f}、削波 0")
    assert tree_hash(orig) == before, "原版目錄改變"
    result["checks"].append("原版目錄雜湊不變")
    result["ok"] = True
except NoticeDone:
    result["ok"] = True
except Exception as e:
    result["ok"] = False
    result["error"] = repr(e)
    if game and game.poll() is None:
        # 還在執行（例如視窗沒出現）：結束它並收下到目前為止的輸出。
        game.kill()
        result["game_killed"] = True
    if game:
        try:
            o, er = game.communicate(timeout=10)
        except subprocess.TimeoutExpired:
            o = er = ""
        result["game_exit"] = game.returncode
        result["game_output"] = ((o or "") + (er or ""))[-2000:]
        print(result["game_exit"], result["game_output"], flush=True)
    raise
finally:
    if game and game.poll() is None:
        game.kill()
    if wine:
        subprocess.run(["wineserver", "-k"], env=env, capture_output=True, timeout=30)
    for p in (rec, pulse):
        if p and p.poll() is None:
            p.terminate()
    xvfb.terminate()
    result["log"] = log
    result["wine"] = wine
    result["binary_sha256"] = hashlib.sha256(binary.read_bytes()).hexdigest()
    result["orig_tree_sha256"] = before
    (out / "result.json").write_text(json.dumps(result, ensure_ascii=False, indent=1) + "\n")
