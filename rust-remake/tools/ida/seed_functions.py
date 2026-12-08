"""在一次性 .i64 副本補建 IDA 未切出的程式入口，並儲存資料庫。

入口分兩類，來源寫在 RUST_REMAKE_SEEDS（逗號分隔的十六進位 IDA 線性位址；
自動找不到邊界的入口寫成「起-迄」，迄為不含的結束位址）：
- 中斷向量或回呼登記指向的位址（由 SET INTERRUPT VECTOR、INT 33h AX=0Ch 的運算元推得）；
- 清單 v1 中沒有任何函式收納的程式碼叢集起點。
只建立指令與函式邊界，不改名、不加語意註解。結果與未定義區段報告寫入 RUST_REMAKE_OUT。
"""
import json
import os
import traceback
from pathlib import Path

import ida_auto
import ida_bytes
import ida_funcs
import ida_loader
import ida_pro
import ida_ua
import idautils

OUT = Path(os.environ.get("RUST_REMAKE_SEED_OUT") or os.environ["RUST_REMAKE_OUT"])


def parse_seed(text):
    start, _, end = text.partition("-")
    return int(start, 16), int(end, 16) if end else None


SEEDS = [parse_seed(x) for x in os.environ["RUST_REMAKE_SEEDS"].split(",") if x]
CODE_LO, CODE_HI = 0x10000, 0x1A410


def make_code(ea):
    if ida_bytes.is_code(ida_bytes.get_flags(ea)):
        return True
    # 先解碼取得指令長度，清掉整段既有定義再建立；只清 1 byte 時，
    # 後面殘留的資料項會讓多位元組指令（如 jmp far）建立失敗。
    insn = ida_ua.insn_t()
    size = ida_ua.decode_insn(insn, ea)
    if size <= 0:
        return False
    ida_bytes.del_items(ea, ida_bytes.DELIT_SIMPLE, size)
    return ida_ua.create_insn(ea) > 0


def make_function(ea, end=None):
    if ida_funcs.get_func(ea) and ida_funcs.get_func(ea).start_ea == ea:
        return "existing"
    if ida_funcs.get_func(ea):
        return "inside:%X" % ida_funcs.get_func(ea).start_ea
    if not make_code(ea):
        return "no-code"
    ida_auto.auto_wait()
    if end is not None:
        # 明示邊界：逐指令建碼直到結束位址，不依賴流程分析。
        at = ea
        while at < end:
            if not make_code(at):
                return "no-code:%X" % at
            at = ida_bytes.get_item_end(at)
        return "added-explicit" if ida_funcs.add_func(ea, end) else "failed-explicit"
    if ida_funcs.add_func(ea):
        return "added"
    bounds = ida_funcs.func_t(ea)
    if ida_funcs.find_func_bounds(bounds, ida_funcs.FIND_FUNC_DEFINE) == ida_funcs.FIND_FUNC_OK:
        if ida_funcs.add_func(ea, bounds.end_ea):
            return "added-bounds"
    return "failed"


def undefined_runs():
    runs = []
    ea = CODE_LO
    while ea < CODE_HI:
        flags = ida_bytes.get_flags(ea)
        if ida_bytes.is_unknown(flags):
            start = ea
            while ea < CODE_HI and ida_bytes.is_unknown(ida_bytes.get_flags(ea)):
                ea += 1
            runs.append(dict(start=start, end=ea, head=(ida_bytes.get_bytes(start, min(16, ea - start)) or b"").hex()))
        else:
            ea = max(ea + 1, ida_bytes.get_item_end(ea))
    return runs


def main():
    ida_auto.auto_wait()
    before = ida_funcs.get_func_qty()
    results = []
    for ea, end in SEEDS:
        results.append(dict(ea=ea, end=end, result=make_function(ea, end)))
    ida_auto.auto_wait()
    after = ida_funcs.get_func_qty()
    ida_loader.save_database(ida_loader.get_path(ida_loader.PATH_TYPE_IDB), 0)
    OUT.write_text(json.dumps(dict(
        schema="sf-rust-ida-seed/1",
        functions_before=before,
        functions_after=after,
        seeds=results,
        undefined_runs=undefined_runs(),
    ), ensure_ascii=False, indent=1) + "\n", encoding="utf-8")


if os.environ.get("RUST_REMAKE_CHAIN") != "1":
    try:
        main()
        ida_pro.qexit(0)
    except BaseException:
        Path(str(OUT) + ".error").write_text(traceback.format_exc(), encoding="utf-8")
        ida_pro.qexit(1)
