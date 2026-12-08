"""同一次 IDA 工作階段先補建函式、存檔，再匯出全量清單。

同一份 .i64 反覆開關會損毀（IDA 9.4 以 library 模式開啟時回報 error code 4），
所以補種與匯出合併成一次執行。環境變數：
RUST_REMAKE_SEEDS、RUST_REMAKE_SEED_OUT（補種報告）、RUST_REMAKE_OUT（清單）、RUST_REMAKE_ORIG（SF.EXE）。
"""
import os
import sys
import traceback
from pathlib import Path

import ida_pro

os.environ["RUST_REMAKE_CHAIN"] = "1"
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

try:
    import seed_functions
    import export_inventory

    seed_functions.main()
    export_inventory.main()
    ida_pro.qexit(0)
except BaseException:
    Path(os.environ["RUST_REMAKE_OUT"] + ".error").write_text(traceback.format_exc(), encoding="utf-8")
    ida_pro.qexit(1)
