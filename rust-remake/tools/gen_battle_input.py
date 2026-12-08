"""產生對戰用的 sf-rust-input/1 按鍵腳本，輸出到 stdout。

選角部分沿用 re/inputs/select-versus-v1.txt（雙打，P1 選 1 號、P2 選 7 號）。對戰部分以
對戰每格開頭的同步點 15D9Fh 計格，每 48 格重複一組動作，涵蓋走近、拳、腳、蹲踢、跳擊、
方向序列加拳，以及 P2 的拳腳與走動。格數跨回合累計。

單打（第二個參數為 single）改用 select-single-v1（P1 選 1 號，電腦代選 P2），只送 P1 的鍵。
第三個參數為 rush 時，P1 從第 1 格起按住右、每 6 格按一次拳，不用上面的動作組。這個打法
在單打贏得一回合，走到計分畫面 13A40h；動作組的打法每回合都輸給電腦。

第四個參數為截止格時，只保留這一格以內的事件。對戰在截止格結束時，之後的事件原版不會送出；
截掉它們讓錄製器可以確認腳本每一列都用上，對戰本身不變。

用法：tools/py.sh rust-remake/tools/gen_battle_input.py [總格數] [versus|single] [mix|rush] [截止格]
  > re/inputs/battle-<模式>-v1.txt（rush 輸出到 battle-single-rush-v1.txt）
"""

import sys

# P1：D 右、A 左、X 下、C 右下、W 上、Tab 拳（位元 4）、左 Shift 腳（位元 5）。
P1 = {"right": 0x20, "left": 0x1E, "down": 0x2D, "downright": 0x2E, "up": 0x11, "punch": 0x0F, "kick": 0x2A}
# P2：方向鍵、Enter 拳、右 Shift 腳。
P2 = {"right": 0x4D, "left": 0x4B, "down": 0x50, "up": 0x48, "punch": 0x1C, "kick": 0x36}

SITE = "15D9F"


def cycle(k, p2=True):
    """第 k 組（從 0 起）的 (相對格, 動作, 掃描碼) 清單。"""
    ev = []

    def tap(at, code, hold=2):
        ev.append((at, "down", code))
        ev.append((at + hold, "up", code))

    tap(0, P1["punch"])
    tap(6, P1["kick"])
    if k % 3 == 2:
        tap(12, P1["up"])
        tap(16, P1["punch"])
    else:
        ev.append((12, "down", P1["down"]))
        tap(14, P1["kick"])
        ev.append((18, "up", P1["down"]))
    tap(22, P1["right"], 6)
    if p2 and k % 4 == 1:
        tap(22, P2["left"], 6)
    if p2:
        tap(30, P2["punch"])
    # 下、右下、右、拳。
    ev.append((36, "down", P1["down"]))
    ev.append((38, "down", P1["downright"]))
    ev.append((38, "up", P1["down"]))
    ev.append((40, "down", P1["right"]))
    ev.append((40, "up", P1["downright"]))
    tap(41, P1["punch"])
    ev.append((43, "up", P1["right"]))
    if p2:
        tap(44, P2["kick"])
    if p2 and k % 5 == 3:
        ev.append((46, "down", P2["down"]))
        ev.append((47, "up", P2["down"]))
    return ev


def main():
    total = int(sys.argv[1]) if len(sys.argv) > 1 else 15000
    mode = sys.argv[2] if len(sys.argv) > 2 else "versus"
    p2 = mode == "versus"
    rush = len(sys.argv) > 3 and sys.argv[3] == "rush"
    cut = int(sys.argv[4]) if len(sys.argv) > 4 else None
    with open(f"/project/rust-remake/re/inputs/select-{mode}-v1.txt", encoding="utf-8") as f:
        select = [ln.rstrip("\n") for ln in f if ln.strip() and not ln.startswith("sf-rust-input") and not ln.startswith("#")]
    if rush:
        head = [f"# 由 tools/gen_battle_input.py {total} {mode} rush 產生。選角同 select-{mode}-v1。",
                "# 對戰以 15D9Fh 計格：P1 從第 1 格起按住右、每 6 格按一次拳；" + ("P2 不按鍵。" if p2 else "P2 由電腦控制。")]
    elif p2:
        head = ["# 由 tools/gen_battle_input.py 產生。選角同 select-versus-v1（P1 選 1 號、P2 選 7 號）。",
                "# 對戰以 15D9Fh 計格：開頭兩人走近，之後每 48 格一組拳、腳、蹲踢或跳擊、走近、",
                "# 方向序列加拳，以及 P2 的拳腳與走動。"]
    else:
        head = [f"# 由 tools/gen_battle_input.py {total} single 產生。選角同 select-single-v1（P1 選 1 號，電腦代選 P2）。",
                "# 對戰以 15D9Fh 計格：開頭 P1 走近，之後每 48 格一組拳、腳、蹲踢或跳擊、走近、",
                "# 方向序列加拳；P2 由電腦控制。"]
    if cut is not None:
        style = "rush" if rush else "mix"
        head.append(f"# 截止格 {cut}（參數 {total} {mode} {style} {cut}）：只保留第 {cut} 格以內的事件。")
    out = ["sf-rust-input/1"] + head
    out += select
    ev = [(1, "down", P1["right"]), (25, "up", P1["right"])]
    if p2:
        ev += [(1, "down", P2["left"]), (25, "up", P2["left"])]
    if rush:
        ev = [(1, "down", P1["right"])]
        for at in range(4, total, 6):
            ev += [(at, "down", P1["punch"]), (at + 2, "up", P1["punch"])]
    k = 0
    while not rush:
        base = 30 + 48 * k
        if base + 48 > total:
            break
        ev += [(base + at, act, code) for at, act, code in cycle(k, p2)]
        k += 1
    if cut is not None:
        ev = [e for e in ev if e[0] <= cut]
    ev.sort(key=lambda e: e[0])
    for at, act, code in ev:
        out.append(f"{SITE} {at} {act:<4} {code:02X}")
    print("\n".join(out))


main()
