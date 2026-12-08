"""SF.EXE 全量清單匯出：段、函式、逐指令、交叉參照、資料項與字串。

只讀一次性 .i64 副本，結果寫入 RUST_REMAKE_OUT 指定的 JSON。
位址一律是 IDA MZ 線性位址（預設映像段 1000h）；runtime 01B9:IP = 線性位址 - 10000h，
與原始檔案偏移（線性位址 - 10000h + 200h 表頭）分開記錄。
本腳本不改名、不寫資料庫，只匯出原始事實；語意另由受版控的位址索引附加。
"""
import hashlib
import json
import os
import struct
import traceback
from pathlib import Path

import ida_auto
import ida_bytes
import ida_entry
import ida_funcs
import ida_kernwin
import ida_lines
import ida_name
import ida_pro
import ida_segment
import ida_ua
import ida_xref
import idautils
import idc

OUT = Path(os.environ["RUST_REMAKE_OUT"])
ORIG = Path(os.environ["RUST_REMAKE_ORIG"])
WANT_SHA = "24b23d41c5fe6015d211b601e44b4e030677363f7232adcf9999c9ddd80d8300"

XREF_NAMES = {}
for name in ("fl_U", "fl_CF", "fl_CN", "fl_JF", "fl_JN", "fl_F", "dr_O", "dr_W", "dr_R", "dr_T", "dr_I", "dr_S"):
    if hasattr(ida_xref, name):
        XREF_NAMES[getattr(ida_xref, name)] = name

OP_TYPES = {}
for name in ("o_void", "o_reg", "o_mem", "o_phrase", "o_displ", "o_imm", "o_far", "o_near"):
    OP_TYPES[getattr(ida_ua, name)] = name


def xname(t):
    return XREF_NAMES.get(t & 0x1F, "type_%d" % t)


def disasm(ea):
    return ida_lines.tag_remove(idc.generate_disasm_line(ea, 0) or "")


def operands(insn):
    result = []
    for op in insn.ops:
        if op.type == ida_ua.o_void:
            break
        result.append(dict(
            n=op.n,
            type=OP_TYPES.get(op.type, "o_%d" % op.type),
            dtype=op.dtype,
            reg=op.reg,
            phrase=op.phrase,
            value=op.value,
            addr=op.addr,
            specval=op.specval,
            text=ida_lines.tag_remove(idc.print_operand(insn.ea, op.n) or ""),
        ))
    return result


def instruction(ea):
    insn = ida_ua.insn_t()
    size = ida_ua.decode_insn(insn, ea)
    raw = ida_bytes.get_bytes(ea, max(size, 1)) or b""
    refs_from = []
    for x in idautils.XrefsFrom(ea, 0):
        if x.type == ida_xref.fl_F:
            continue
        refs_from.append(dict(to=x.to, type=xname(x.type), code=bool(x.iscode)))
    return dict(
        ea=ea,
        size=size,
        bytes=raw.hex(),
        mnem=idc.print_insn_mnem(ea),
        text=disasm(ea),
        ops=operands(insn) if size > 0 else [],
        refs_from=refs_from,
        cmt=idc.get_cmt(ea, 0) or "",
        rcmt=idc.get_cmt(ea, 1) or "",
    )


def refs_to(ea):
    result = []
    for x in idautils.XrefsTo(ea, 0):
        if x.type == ida_xref.fl_F:
            continue
        f = ida_funcs.get_func(x.frm)
        result.append(dict(frm=x.frm, type=xname(x.type), code=bool(x.iscode), func=f.start_ea if f else None))
    return result


def main():
    ida_auto.auto_wait()
    raw = ORIG.read_bytes()
    digest = hashlib.sha256(raw).hexdigest()
    if digest != WANT_SHA:
        raise SystemExit("SF.EXE SHA-256 不符：" + digest)

    # MZ 表頭與重定位，供映像比對
    cparhdr = struct.unpack_from("<H", raw, 8)[0]
    crlc = struct.unpack_from("<H", raw, 6)[0]
    lfarlc = struct.unpack_from("<H", raw, 0x18)[0]
    header = cparhdr * 16
    relocs = []
    for i in range(crlc):
        off, seg = struct.unpack_from("<HH", raw, lfarlc + i * 4)
        relocs.append(seg * 16 + off)
    image = raw[header:]
    reloc_bytes = set()
    for r in relocs:
        reloc_bytes.update((r, r + 1))
    mismatches = []
    for i, b in enumerate(image):
        got = ida_bytes.get_byte(0x10000 + i)
        if got != b and i not in reloc_bytes:
            mismatches.append(i)

    segments = []
    for i in range(ida_segment.get_segm_qty()):
        s = ida_segment.getnseg(i)
        segments.append(dict(
            name=ida_segment.get_segm_name(s),
            sclass=ida_segment.get_segm_class(s),
            start=s.start_ea,
            end=s.end_ea,
            selector=s.sel,
            para_base=ida_segment.get_segm_para(s),
            bitness=s.bitness,
        ))

    functions = []
    in_function = set()
    for start in idautils.Functions():
        f = ida_funcs.get_func(start)
        items = list(idautils.FuncItems(start))
        in_function.update(items)
        callees = set()
        for ea in items:
            for x in idautils.XrefsFrom(ea, 0):
                if x.type in (ida_xref.fl_CN, ida_xref.fl_CF):
                    callees.add(x.to)
        chunks = [dict(start=c[0], end=c[1]) for c in idautils.Chunks(start)]
        functions.append(dict(
            start=start,
            end=f.end_ea,
            name=ida_funcs.get_func_name(start),
            flags=f.flags,
            chunks=chunks,
            callers=refs_to(start),
            callees=sorted(callees),
            instructions=[instruction(ea) for ea in items],
        ))

    orphans = []
    data_items = []
    for s in segments:
        for ea in idautils.Heads(s["start"], s["end"]):
            flags = ida_bytes.get_flags(ea)
            if ida_bytes.is_code(flags):
                if ea not in in_function:
                    orphans.append(instruction(ea))
                continue
            name = ida_name.get_name(ea)
            refs = refs_to(ea)
            if not name and not refs:
                continue
            size = ida_bytes.get_item_size(ea)
            data_items.append(dict(
                ea=ea,
                name=name,
                size=size,
                flags=flags,
                is_strlit=ida_bytes.is_strlit(flags),
                bytes=(ida_bytes.get_bytes(ea, min(size, 64)) or b"").hex(),
                text=disasm(ea),
                refs_to=refs,
            ))

    strings = [dict(ea=s.ea, length=s.length, value=str(s), refs_to=refs_to(s.ea)) for s in idautils.Strings()]
    entries = []
    for i in range(ida_entry.get_entry_qty()):
        ordinal = ida_entry.get_entry_ordinal(i)
        entries.append(dict(ordinal=ordinal, ea=ida_entry.get_entry(ordinal), name=ida_entry.get_entry_name(ordinal)))

    result = dict(
        schema="sf-rust-ida-inventory/1",
        tool="IDA " + ida_kernwin.get_kernel_version(),
        input_name=ORIG.name,
        input_sha256=digest,
        address_space="IDA MZ linear, default image segment 1000h; runtime 01B9:IP = linear - 10000h; file offset = linear - 10000h + header",
        mz=dict(header_bytes=header, image_bytes=len(image), relocations=relocs),
        image_check=dict(compared=len(image), mismatches_outside_relocs=mismatches[:64], mismatch_count=len(mismatches)),
        function_count=len(functions),
        segments=segments,
        entries=entries,
        functions=functions,
        orphan_code=orphans,
        data_items=data_items,
        strings=strings,
        limitation="原始事實匯出；直接 xref 不含經暫存器或基址的間接讀寫；語意不在本檔",
    )
    OUT.write_text(json.dumps(result, ensure_ascii=False) + "\n", encoding="utf-8")


if os.environ.get("RUST_REMAKE_CHAIN") != "1":
    try:
        main()
        ida_pro.qexit(0)
    except BaseException:
        Path(str(OUT) + ".error").write_text(traceback.format_exc(), encoding="utf-8")
        ida_pro.qexit(1)
