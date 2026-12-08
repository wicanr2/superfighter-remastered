"""把記憶體 dump 切出的二進位區塊（以 -b 指定載入段）從已知入口反組譯，輸出 .asm。

用於 NOKEY.EXE、SF.COM 這類壓縮或自解密的程式：檔案本身只有密文，要從 dosgolem 在
SF.EXE 進入點存下的常駐記憶體分析。環境變數：
RUST_REMAKE_FUNCS（逗號分隔的十六進位 IDA 線性位址）、RUST_REMAKE_OUT（.asm 輸出）。
"""
import os
import traceback
from pathlib import Path

import ida_auto
import ida_bytes
import ida_funcs
import ida_pro
import ida_ua
import idautils
import idc

OUT = Path(os.environ["RUST_REMAKE_OUT"])


def main():
    ida_auto.auto_wait()
    # 二進位檔預設不是 16 位元；先改段屬性並清掉錯誤解碼。
    for seg_ea in idautils.Segments():
        idc.set_segm_attr(seg_ea, idc.SEGATTR_BITNESS, 0)
        end = idc.get_segm_end(seg_ea)
        ida_bytes.del_items(seg_ea, ida_bytes.DELIT_SIMPLE, end - seg_ea)
    ida_auto.auto_wait()
    for text in os.environ["RUST_REMAKE_FUNCS"].split(","):
        ea = int(text, 16)
        seg = idc.get_segm_start(ea) >> 4
        idc.split_sreg_range(ea, "ds", seg, idc.SR_user)
        insn = ida_ua.insn_t()
        size = ida_ua.decode_insn(insn, ea)
        if size > 0:
            ida_bytes.del_items(ea, ida_bytes.DELIT_SIMPLE, size)
        ida_ua.create_insn(ea)
        ida_auto.auto_wait()
        ida_funcs.add_func(ea)
    ida_auto.auto_wait()
    idc.gen_file(idc.OFILE_ASM, str(OUT), idc.get_inf_attr(idc.INF_MIN_EA), idc.get_inf_attr(idc.INF_MAX_EA), 0)


try:
    main()
    ida_pro.qexit(0)
except BaseException:
    Path(str(OUT) + ".error").write_text(traceback.format_exc(), encoding="utf-8")
    ida_pro.qexit(1)
