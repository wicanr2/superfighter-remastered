#!/usr/bin/env python3
"""產生 rust-remake/re/functions.json：IDA 清單每個函式的子系統、首次使用階段與翻譯狀態。

    python3 classify_functions.py INVENTORY OUT [COV_DIR 或萬用字元...]

依據：
- 翻譯狀態：sf-game、sf-machine 原始碼以 `XXXXXh` 或 `0xXXXXX` 註記函式起點的模組。
  只在 ds.rs 出現的註記是資料欄位的寫入者說明，sf-machine 的 draw.rs（模組名 draw_events）
  是繪製事件來自哪個函式的說明，都不算翻譯。起點沒有註記、但函式範圍內
  有其他位址被註記時記為部分翻譯（IDA 把幾段程式併成一個函式）。
- 首次使用階段：`trace_rec -coverage` 的 coverage.json 給出第一次命中時的 trace 序號，
  階段取該序號之前最後一個階段標記同步點（STAGE_MARKERS）。多份錄製取流程最早的階段。
- 未命中或未翻譯的原因：NOTES 逐條記錄，依 IDA 呼叫關係、指令與規格。

COV_DIR 是 workplace/rust-remake/oracle/cov-* 目錄，內含 coverage.json 與 trace.txt；
每份都對應一份 lockstep 通過的 trace（COVERAGE_RUNS）。輸出只有位址、名稱與分類，
不含原版 bytes。只讀輸入，輸出寫到 OUT。
"""
import glob
import hashlib
import json
import os
import re
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
SEG001 = (0x1829A, 0x1A410)
GFX_IN_SEG001 = 0x1A292  # 1A292h 起是圖形與時間輔助（wait_ticks、decode_rle、fade）

# 覆蓋率錄製與它重跑的 lockstep trace（同一份輸入腳本、同一停止點）。
COVERAGE_RUNS = {
    "cov-title-select-mouse": "trace-title-select-mouse-v1",
    "cov-battle-demo": "trace-battle-demo-v1",
    "cov-battle-demo-abort": "trace-battle-demo-abort-v1",
    "cov-title-config-quit": "trace-title-config-quit-v1",
    "cov-battle-pause": "trace-battle-pause-v1",
    "cov-select-cheat": "trace-select-cheat-v1",
    "cov-result-single-continue": "trace-result-single-continue-v1",
    "cov-result-single-name": "trace-result-single-name-v1",
    "cov-battle-single-rush": "trace-battle-single-rush-v1",
    "cov-battle-draw": "trace-battle-draw-v1",
    "cov-result-versus": "trace-result-versus-v1",
    "cov-clear-easy": "trace-clear-easy-v1",
    "cov-clear-hard": "trace-clear-hard-v1",
    "cov-clear-d1c0": "trace-clear-d1c0-v1",
    "cov-clear-d1c5": "trace-clear-d1c5-v1",
    "cov-assist-d1c2": "trace-assist-d1c2-v1",  # 通關輔助（規格 055）
    "cov-assist-d1c3": "trace-assist-d1c3-v1",  # 通關輔助（規格 055）
    "cov-assist-d1c4": "trace-assist-d1c4-v1",  # 通關輔助（規格 055）
    "cov-assist-d1c6": "trace-assist-d1c6-v1",  # 通關輔助（規格 055）
    "cov-assist-d1c7": "trace-assist-d1c7-v1",  # 通關輔助（規格 055）
}

# 階段標記：trace 走到這些同步點時切換階段。
STAGE_MARKERS = {
    0x10793: "boot",
    0x102CA: "title",
    0x10D42: "config",
    0x106B8: "select",
    0x1072B: "select",
    0x10752: "select",
    0x1110B: "select",
    0x15D16: "battle",
    0x160AA: "result",
    0x17538: "hiscore",
    0x174FE: "ending",
    0x10847: "quit",
}
STAGE_ORDER = ["boot", "title", "config", "select", "battle", "result", "hiscore", "ending", "quit"]
# 通關輔助錄製的名稱前綴（規格 055）。
ASSIST_PREFIX = "cov-assist-"

# 經中斷向量或 INT 33h 回呼進入的處理常式：中斷送達的那一步連同第一道指令一起執行，
# 入口 hook 計不到（規格 051 中斷掛勾一列）。
VECTOR_ENTRIES = {
    0x1524C: ("INT 9", "battle", "對戰開始時由 1522Ah 安裝，結束時由 15370h 還原"),
    0x185DC: ("INT 8", None, "音效 driver 啟動時才安裝；dosgolem 沒有音效裝置，driver 不啟動"),
    0x18726: ("INT 61h", None, "音效 driver 啟動時才安裝；dosgolem 沒有音效裝置，driver 不啟動"),
}

NO_CALLER = "IDA 沒有程式碼呼叫者，各份覆蓋率錄製都沒有走到"
DRIVER = "音效 driver 內部。dosgolem 沒有音效裝置，driver 偵測回 0 不啟動；依規格 051 只對齊呼叫層"

# 起點沒有翻譯註記的函式：子系統與原因。
NOTES = {
    0x10609: ("mouse", "重設滑鼠（INT 33h AX=0）後返回。" + NO_CALLER),
    0x11319: ("select", "以第二、三組密技比對位置比對輸入（ds.rs 的密技欄位說明）。" + NO_CALLER),
    0x11749: ("input", "等 201h 低 4 位元歸零後以 3 觸發數兩軸，與 117A3h 前段相同；只有自身迴圈跳回入口。" + NO_CALLER),
    0x13E9E: ("draw", "等垂直回掃後以 ds:1334h、132Eh 設 CRTC 顯示起點。" + NO_CALLER),
    0x13F1A: ("draw", "A000h 整段填 0Fh。" + NO_CALLER),
    0x15F23: ("gfx", "以堆疊參數逐列複製矩形，與 16596h 同形。" + NO_CALLER),
    0x16069: ("gfx", "A000h 前 7D00h 字填 F0F0h。" + NO_CALLER),
    0x1607B: ("result", "把 es:0、es:2 存到 ds:422Ah、422Ch。" + NO_CALLER),
    0x17A7F: ("hiscore", "以 INT 33h AX=3 等滑鼠鍵全部放開；只有自身迴圈跳回入口。" + NO_CALLER),
    0x17D0B: ("hiscore", "等垂直回掃後送 256 色；只由 17D2Ch 呼叫"),
    0x17D2C: ("hiscore", "呼叫 17BD9h、17C71h 等排行榜輔助與 198ADh。" + NO_CALLER),
    0x17E88: ("protect", "清空 BIOS 鍵盤緩衝；只由 18059h 呼叫，屬 1814Ah 路徑"),
    0x17EA5: ("gfx", "以堆疊參數把字組複製到 ds:48h 起的色盤。" + NO_CALLER),
    0x17EC2: ("gfx", "A000h 前 7D00h 字填 F0F0h。" + NO_CALLER),
    0x17ED4: ("protect", "1814Ah 的輔助"),
    0x17EEC: ("protect", "1814Ah 的輔助（經 17F34h 等呼叫）"),
    0x17F1A: ("protect", "送色號 61h 起 8 色。" + NO_CALLER),
    0x17F34: ("protect", "1814Ah 的輔助"),
    0x17F66: ("protect", "1814Ah 的輔助"),
    0x17F94: ("protect", "1814Ah 的輔助"),
    0x17FC3: ("protect", "1814Ah 的輔助"),
    0x17FF2: ("protect", "1814Ah 的輔助"),
    0x18059: ("protect", "1814Ah 的輔助：讀鍵盤"),
    0x18135: ("protect", "1814Ah 的輔助：ds:45EFh 起填 1–9"),
    0x19E90: ("audio_driver", "數位音效裝置偵測：依序以 220h、240h、210h 等埠為基底呼叫 1A0D2h。Rust 版不翻譯偵測程序，結果由 Host 的 sound_digital 讀取提供（audio.rs）"),
    0x1A0D2: ("audio_driver", "偵測的一步：基底＋6 寫 1 再寫 0，經 1A0FCh 讀回應。結果由 Host 提供"),
    0x1A0FC: ("audio_driver", "偵測的一步：等基底＋0Eh 位元 7 設起後讀基底＋0Ah，逾時回 CF。結果由 Host 提供"),
    0x1A2EA: ("debug", "開頭以 INT 21h AH=2 印 AX 的十六進位。IDA 把 1A34Ch（色盤全黑）、1A35Eh（淡入淡出）併入此函式，這兩段已翻譯"),
}

# 已翻譯但覆蓋率錄製沒有走到的原因，依函式所在路徑。
UNTRACED = {
    "ending": "難度 1、2 依 P1 角色走的結局（17494h 分派）；通關 trace 有難度 0、難度 1 P1 為 0 號與 5 號、難度 2 P1 為 1 號，以及以通關輔助錄製的難度 1 P1 為 2、3、4、6、7 號（規格 055）",
    "joystick": "dosgolem 201h 回 FFh，搖桿路徑走不到",
}

# 個別函式沒有走到的原因。
UNTRACED_AT = {
    0x1814A: "ds:650h 為 0 時才由 11631h 呼叫；正常啟動鏈下不成立（規格 052）",
}


def hexs(a):
    return "%05X" % a


# 註記不算翻譯的模組：資料欄位的寫入者說明、繪製事件的來源說明。
NOT_TRANSLATION = {"ds", "draw_events"}


def load_sources():
    # 模組名即子系統名。sf-machine 的 draw.rs 另名 draw_events；兩個 crate 的 lib.rs 合併。
    src = {}
    for crate in ("sf-game", "sf-machine"):
        for p in sorted(glob.glob(os.path.join(ROOT, "crates", crate, "src", "*.rs"))):
            m = os.path.basename(p)[:-3]
            if (crate, m) == ("sf-machine", "draw"):
                m = "draw_events"
            src[m] = src.get(m, "") + open(p, encoding="utf-8").read() + "\n"
    return src


ADDR_TOKEN = re.compile(r"\b([0-9A-Fa-f]{5})[hH]\b|\b0x([0-9A-Fa-f]{5})\b")


def address_sets(src):
    return {m: {int(x or y, 16) for x, y in ADDR_TOKEN.findall(t)} for m, t in src.items()}


def mentions(sets, a):
    return [m for m, s in sets.items() if a in s]


def primary_module(src, a, mods):
    # 函式的 doc 註解（/// XXXXXh…）所在模組優先；否則取註記最多的模組。
    doc = re.compile(r"^\s*///.*\b%05X[hH]\b" % a, re.M)
    for m in mods:
        if doc.search(src[m]):
            return m
    return max(mods, key=lambda m: len(re.findall(r"\b%05X[hH]\b|\b0x%05X\b" % (a, a), src[m], re.I)))


def stage_index(trace_path):
    """回傳 [(seq, stage)]：序號 seq 的同步點之後進入 stage。"""
    out = []
    for line in open(trace_path, encoding="utf-8"):
        if not line.startswith("S "):
            continue
        f = line.split()
        site = int(f[2], 16)
        if site in STAGE_MARKERS:
            out.append((int(f[1]), STAGE_MARKERS[site]))
    return out


def stage_at(index, seq):
    cur = None
    for s, st in index:
        if s >= seq:
            break
        cur = st
    return cur


def main():
    inv_path, out_path = sys.argv[1], sys.argv[2]
    cov_dirs = sorted(d for pat in sys.argv[3:] for d in glob.glob(pat))
    inv = json.load(open(inv_path, encoding="utf-8"))
    addr = json.load(open(os.path.join(ROOT, "re", "addresses.json"), encoding="utf-8"))
    named = {e["linear"]: e for e in addr["code"]}
    src = load_sources()
    sets = address_sets(src)

    runs = []
    first = {}  # start -> (stage, run)
    for d in cov_dirs:
        run = os.path.basename(os.path.normpath(d))
        if run not in COVERAGE_RUNS:
            sys.exit("未登錄的覆蓋率錄製：" + run)
        cov = json.load(open(os.path.join(d, "coverage.json"), encoding="utf-8"))
        index = stage_index(os.path.join(d, "trace.txt"))
        # 程式離開時錄製器附上原版的主控台輸出；那是原版內容，不寫進分類檔。
        end = cov["end"].split("，主控台")[0]
        runs.append({"run": run, "lockstep_trace": COVERAGE_RUNS[run], "end": end, "hit": len(cov["hits"])})
        for key, h in cov["hits"].items():
            a = int(key, 16)
            st = stage_at(index, h["first_seq"])
            old = first.get(a)
            # 通關輔助的錄製（規格 055）改過對戰規則：只有一般錄製都沒走到的函式才以它為首次使用。
            rank = lambda s, r: (r.startswith(ASSIST_PREFIX), STAGE_ORDER.index(s))
            if old is None or rank(st, run) < rank(*old):
                first[a] = (st, run)

    rows = []
    for f in sorted(inv["functions"], key=lambda f: f["start"]):
        a, end = f["start"], f["end"]
        seg = "seg001" if SEG001[0] <= a < SEG001[1] else "seg000"
        mods = [m for m in mentions(sets, a) if m not in NOT_TRANSLATION]
        inner = sorted({m for b in range(a + 1, end) for m in mentions(sets, b) if m not in NOT_TRANSLATION}) if not mods else []
        callers = sorted({c["func"] for c in f.get("callers", []) if c.get("func") and c["func"] != a})
        note = None
        if mods:
            subsystem = primary_module(src, a, mods)
            translation = "呼叫層" if seg == "seg001" and a < GFX_IN_SEG001 else "已翻譯"
        elif inner:
            subsystem, note = NOTES.get(a, (inner[0], None))
            translation = "部分翻譯"
        elif a in NOTES:
            subsystem, note = NOTES[a]
            translation = "未翻譯"
        elif seg == "seg001" and a < GFX_IN_SEG001:
            subsystem, note = "audio_driver", DRIVER
            translation = "未翻譯"
        else:
            sys.exit("函式 %s 沒有翻譯註記也沒有 NOTES 條目" % hexs(a))

        hit = first.get(a)
        entry = {
            "start": hexs(a),
            "end": hexs(end),
            "segment": seg,
            "ida_name": f["name"],
            "subsystem": subsystem,
            "translation": translation,
            "rust": sorted(mods or inner),
            "callers": [hexs(c) for c in callers],
        }
        if a in named:
            entry["name"] = named[a]["name"]
            entry["level"] = named[a]["level"]
        if hit:
            entry["first_stage"], entry["first_run"] = hit
        elif a in VECTOR_ENTRIES:
            vec, stage, why = VECTOR_ENTRIES[a]
            entry["entered_by"] = vec
            if stage:
                entry["first_stage"] = stage
            note = "經 %s 進入，入口 hook 計不到；%s" % (vec, why) + ("。" + note if note else "")
        elif note is None:
            if a in UNTRACED_AT:
                note = UNTRACED_AT[a]
            elif subsystem == "ending":
                note = UNTRACED["ending"]
            elif "joystick" in entry.get("name", "") or subsystem == "input":
                note = UNTRACED["joystick"]
            elif seg == "seg001":
                note = DRIVER
            elif not callers:
                note = NO_CALLER
            else:
                note = "覆蓋率錄製沒有走到；呼叫者 " + "、".join(hexs(c) + "h" for c in callers)
        if note:
            entry["note"] = note
        entry["verified"] = bool(hit) and translation in ("已翻譯", "呼叫層", "部分翻譯")
        rows.append(entry)

    out = {
        "schema": "sf-rust-functions/1",
        "inventory": {"name": os.path.basename(inv_path), "sha256": hashlib.sha256(open(inv_path, "rb").read()).hexdigest(), "function_count": len(rows)},
        "stages": STAGE_ORDER,
        "stage_markers": {hexs(k): v for k, v in sorted(STAGE_MARKERS.items())},
        "coverage_runs": runs,
        "rules": [
            "translation：已翻譯＝sf-game／sf-machine 以位址註記函式起點；呼叫層＝seg001 音效 driver 只翻譯遊戲呼叫的介面；部分翻譯＝只有函式範圍內的其他位址被註記；未翻譯＝見 note",
            "first_stage：覆蓋率錄製第一次命中時，trace 中最後一個階段標記同步點的階段；多份取流程最早者",
            "verified：覆蓋率錄製命中、且該錄製對應的 lockstep trace 通過",
        ],
        "functions": rows,
    }
    with open(out_path, "w", encoding="utf-8") as fp:
        json.dump(out, fp, ensure_ascii=False, indent=1)
        fp.write("\n")
    summary = {}
    for r in rows:
        k = (r["translation"], "hit" if r.get("first_run") else "miss")
        summary[k] = summary.get(k, 0) + 1
    print(len(rows), sorted(summary.items()))


if __name__ == "__main__":
    main()
