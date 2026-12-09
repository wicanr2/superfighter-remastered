"""建立 Rust 對拍專用的 dosgolem 副本，補上 MS-DOS 的除法溢位預設處理（規格 054）。

來源是 Go 版使用的 workplace/dosgolem-source，先逐檔核對 workplace/dosgolem-patched-manifest.json，
再把清單內的檔案複製到 workplace/rust-remake/dosgolem-oracle，只改那份副本。
Go 版的副本與清單不動，所以 Go 版建置的來源核對照舊成立。

用法（容器內，專案掛 /project）：python -I /project/rust-remake/tools/oracle/prepare_dosgolem.py
輸出：副本、workplace/rust-remake/dosgolem-oracle-manifest.json 與
workplace/rust-remake/dosgolem-divide-overflow.patch。後者必須與已提交的
rust-remake/tools/oracle/dosgolem-divide-overflow.patch 相同（第一次產生時沒有可比的檔，照印出的路徑複製）。
"""
import difflib
import hashlib
import json
import pathlib
import shutil
import sys

ROOT = pathlib.Path("/project")
WORK = ROOT / "workplace"
OUT = WORK / "rust-remake"
SOURCE = WORK / "dosgolem-source"
PARENT = WORK / "dosgolem-patched-manifest.json"
TARGET = OUT / "dosgolem-oracle"
COMMITTED = ROOT / "rust-remake/tools/oracle/dosgolem-divide-overflow.patch"

RELATIVE = "internal/dos/dos.go"
ANCHOR = "\tcase 0x20:\n\t\td.exit(c, 0)\n"
REPLACEMENT = (
    "\tcase 0x00:\n"
    "\t\t// 除法例外，向量仍是預設 stub（程式沒有裝自己的處理常式）。照 MS-DOS 的預設處理\n"
    "\t\t// DIVOV（MS-DOS 4.0 `v4.0/src/DOS/CTRLC.ASM`）：經主控台印出 CR LF「Divide overflow」\n"
    "\t\t// CR LF（`MSDOS.SKL` 的 DIVMES），再走 Ctrl-C 中止，以 EXIT、AL=0 結束目前的程式。\n"
    "\t\t// 結束類型（AH=4Dh 回報的 AH=1）沒有模型化。\n"
    "\t\td.Console = append(d.Console, \"\\r\\nDivide overflow\\r\\n\"...)\n"
    "\t\td.exit(c, 0)\n"
    + ANCHOR
)

TEST_NAME = "internal/dos/sfrs_divide_overflow_test.go"
TEST_SOURCE = '''package dos

import (
	"strings"
	"testing"

	"github.com/wicanr2/dosgolem/internal/machine"
)

// 除法溢位：向量仍是預設時照 MS-DOS 的 DIVOV 印訊息並以 AL=0 結束；
// 程式自己裝了處理常式時交給它（規格 054）。
func TestDivideOverflowDefaultHandler(t *testing.T) {
	overflow := []byte{
		0xB8, 0x00, 0x00, // mov ax,0
		0xBA, 0x0A, 0x00, // mov dx,10
		0xBB, 0x0A, 0x00, // mov bx,10
		0xF7, 0xF3, // div bx：000A0000h / 10 = 10000h，商超過 16 位元
		0xB8, 0x2A, 0x4C, 0xCD, 0x21, // 不該走到：以 42 結束
	}
	own := append([]byte{
		0xBA, 0x18, 0x01, // mov dx,0118h（處理常式）
		0xB8, 0x00, 0x25, // mov ax,2500h
		0xCD, 0x21, // 設 INT 0 向量
	}, overflow...)
	own = append(own, 0xB8, 0x07, 0x4C, 0xCD, 0x21) // 0118h：以 7 結束
	cases := []struct {
		name    string
		program []byte
		code    uint8
		message bool
	}{
		{"default", overflow, 0, true},
		{"own_handler", own, 7, false},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			m := machine.New()
			if err := m.LoadCOM(tc.program); err != nil {
				t.Fatal(err)
			}
			d := New(m, t.TempDir())
			defer d.Close()
			d.Install()
			for i := 0; i < 10_000 && !d.Exited; i++ {
				if err := m.Step(); err != nil {
					t.Fatal(err)
				}
			}
			got := string(d.Console)
			if !d.Exited || d.ExitCode != tc.code {
				t.Fatalf("exited=%v code=%d console=%q", d.Exited, d.ExitCode, got)
			}
			if strings.HasSuffix(got, "\\r\\nDivide overflow\\r\\n") != tc.message {
				t.Fatalf("console=%q", got)
			}
		})
	}
}
'''


def sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def main() -> int:
    parent = json.loads(PARENT.read_text())
    for record in parent["tracked_files"]:
        if sha((SOURCE / record["name"]).read_bytes()) != record["sha256"]:
            raise SystemExit(f"Go 版副本與清單不符：{record['name']}")
    if TARGET.exists():
        raise SystemExit(f"{TARGET} 已存在；確認是本工具建立的副本後刪除再執行")

    old = (SOURCE / RELATIVE).read_text()
    if old.count(ANCHOR) != 1 or "case 0x00:" in old.split("switch n {", 1)[1].split("default:", 1)[0]:
        raise SystemExit("錨點不唯一或已有 INT 0 分支，不自動改寫")
    new = old.replace(ANCHOR, REPLACEMENT)
    patch = "".join(difflib.unified_diff(
        old.splitlines(keepends=True), new.splitlines(keepends=True),
        fromfile="a/" + RELATIVE, tofile="b/" + RELATIVE))

    for record in parent["tracked_files"]:
        dst = TARGET / record["name"]
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(SOURCE / record["name"], dst)
    (TARGET / RELATIVE).write_text(new)
    (TARGET / TEST_NAME).write_text(TEST_SOURCE)

    records = []
    for record in parent["tracked_files"]:
        records.append({"name": record["name"], "sha256": sha((TARGET / record["name"]).read_bytes())})
    records.append({"name": TEST_NAME, "sha256": sha(TEST_SOURCE.encode())})
    manifest = {
        "source": parent["source"],
        "head": parent["head"],
        "parent_manifest_file": "workplace/dosgolem-patched-manifest.json",
        "parent_manifest_sha256": sha(PARENT.read_bytes()),
        "scope": "Rust 對拍專用副本；只加 INT 0 的 MS-DOS 預設處理與其回歸測試，Go 版副本不變",
        "patch": {"file": "rust-remake/tools/oracle/dosgolem-divide-overflow.patch",
                  "sha256": sha(patch.encode()), "spec": "docs/spec/054-dos-divide-overflow.md"},
        "tracked_files": records,
        "tracked_files_digest": sha(json.dumps(records, sort_keys=True).encode()),
    }
    (OUT / "dosgolem-oracle-manifest.json").write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n")
    (OUT / "dosgolem-divide-overflow.patch").write_text(patch)
    if COMMITTED.exists() and COMMITTED.read_text() != patch:
        raise SystemExit(f"產生的補丁與已提交的 {COMMITTED} 不同")
    print(json.dumps({"files": len(records), "patch_sha256": manifest["patch"]["sha256"],
                      "committed": COMMITTED.exists()}, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    sys.exit(main())
