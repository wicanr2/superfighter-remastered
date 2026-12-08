// Command boot_probe 以 dosgolem 正常啟動鏈執行原版，記錄 SF.EXE 進入點的機器狀態、
// DOS 記憶體配置、檔案操作與到第一次標題選單前的中斷向量設定。
//
// 只讀原版；輸出含原版 bytes 的快照，只能留在 workplace/rust-remake。
package main

import (
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"flag"
	"fmt"
	"os"
	"path/filepath"

	"github.com/wicanr2/dosgolem/oracle"
)

const codeSeg = 0x01b9

type snapshot struct {
	Label   string      `json:"label"`
	Steps   uint64      `json:"steps"`
	Regs    oracle.Regs `json:"regs"`
	IVT     []string    `json:"ivt_00_7f"`
	MemFile string      `json:"memory_file"`
	MemSHA  string      `json:"memory_sha256"`
}

func take(o *oracle.Oracle, out, label string) snapshot {
	mem := o.Bytes(oracle.Far(0, 0), 0xA0000)
	name := label + ".mem"
	if err := os.WriteFile(filepath.Join(out, name), mem, 0o644); err != nil {
		panic(err)
	}
	sum := sha256.Sum256(mem)
	ivt := make([]string, 0x80)
	for i := range ivt {
		ivt[i] = fmt.Sprintf("%04X:%04X", o.Word(oracle.Far(0, uint16(i*4+2))), o.Word(oracle.Far(0, uint16(i*4))))
	}
	return snapshot{Label: label, Steps: o.Steps(), Regs: o.Regs(), IVT: ivt, MemFile: name, MemSHA: hex.EncodeToString(sum[:])}
}

func main() {
	root := flag.String("root", "/orig", "原版目錄（唯讀）")
	out := flag.String("out", "", "輸出目錄")
	scratch := flag.String("scratch", "", "可寫暫存目錄")
	budget := flag.Uint64("budget", 120_000_000, "最多執行指令數")
	flag.Parse()
	if *out == "" || *scratch == "" {
		panic("需要 -out 與 -scratch")
	}
	o, err := oracle.LoadProgram(filepath.Join(*root, "NOKEY.EXE"), *root, " /y")
	if err != nil {
		panic(err)
	}
	o.SetScratch(*scratch)
	o.Enqueue("SF.COM", "")
	o.TraceInt21()
	o.TraceMem()
	o.TraceFiles()

	var snaps []snapshot
	hits := map[string]int{}
	stop := false
	hook := func(label string, linear uint16, keep bool) {
		o.OnCall(oracle.Far(codeSeg, linear), func(o *oracle.Oracle) {
			hits[label]++
			if hits[label] == 1 && keep {
				snaps = append(snaps, take(o, *out, label))
			}
			if label == "title_menu_10634" {
				stop = true
			}
		})
	}
	hook("start_10793", 0x0793, true)
	hook("after_alloc_10029", 0x0029, false)
	hook("after_calibrate_107b4", 0x07b4, true)
	hook("title_menu_10634", 0x0634, true)

	var runErr string
	for done := uint64(0); done < *budget && !stop; done += 1_000_000 {
		if err := o.Run(1_000_000); err != nil {
			runErr = err.Error()
			break
		}
	}
	result := map[string]any{
		"schema":        "sf-rust-boot-probe/1",
		"steps":         o.Steps(),
		"stopped_at":    stop,
		"run_error":     runErr,
		"hits":          hits,
		"snapshots":     snaps,
		"exec_log":      o.ExecLog(),
		"mem_calls":     o.MemCalls(),
		"file_ops":      o.FileOps(),
		"int21_trace":   o.Int21Trace(),
		"opened":        o.Opened(),
		"missing":       o.Missing(),
		"unimplemented": o.Unimplemented(),
		"timer_hz":      o.TimerHz(),
		"steps_per_tick": o.StepsPerTick(),
	}
	b, _ := json.MarshalIndent(result, "", " ")
	if err := os.WriteFile(filepath.Join(*out, "boot-probe.json"), append(b, '\n'), 0o644); err != nil {
		panic(err)
	}
	fmt.Println("ok", o.Steps(), stop, runErr)
}
