// Command patch_probe 找出 SF.EXE 進入後改寫其程式區（seg000）的指令位置與時間。
// 從進入點開始監看 runtime 線性 01B90h–09E2Ah 的寫入，到標題選單入口停止，
// 並記錄寫入者所在記憶體區塊的擁有者與中斷向量，判斷改寫來自哪個程式。
// 輸出含寫入者附近的原始 bytes，只能留在 workplace。
package main

import (
	"encoding/hex"
	"encoding/json"
	"flag"
	"fmt"
	"os"
	"path/filepath"

	"github.com/wicanr2/dosgolem/oracle"
)

func ivt(o *oracle.Oracle, n int) string {
	return fmt.Sprintf("%04X:%04X", o.Word(oracle.Far(0, uint16(n*4+2))), o.Word(oracle.Far(0, uint16(n*4))))
}

func main() {
	root := flag.String("root", "/orig", "原版目錄（唯讀）")
	out := flag.String("out", "", "輸出目錄")
	scratch := flag.String("scratch", "", "可寫暫存目錄")
	flag.Parse()
	o, err := oracle.LoadProgram(filepath.Join(*root, "NOKEY.EXE"), *root, " /y")
	if err != nil {
		panic(err)
	}
	o.SetScratch(*scratch)
	o.Enqueue("SF.COM", "")
	var writes *[]oracle.MemWrite
	vectors := map[string]map[string]string{}
	snap := func(label string) {
		m := map[string]string{}
		for _, n := range []int{0x08, 0x09, 0x10, 0x13, 0x16, 0x1C, 0x21, 0x2F, 0x33, 0x60, 0x61, 0x62, 0x63, 0x65} {
			m[fmt.Sprintf("%02X", n)] = ivt(o, n)
		}
		vectors[label] = m
	}
	started, stop := false, false
	entryRegs := oracle.Regs{}
	o.OnCall(oracle.Far(0x01b9, 0x0793), func(o *oracle.Oracle) {
		if started {
			return
		}
		started = true
		entryRegs = o.Regs()
		snap("entry")
		writes = o.WatchWritesAt(0x1B90, 0x9E2A)
	})
	o.OnCall(oracle.Far(0x01b9, 0x02CA), func(o *oracle.Oracle) {
		if started {
			stop = true
			snap("title_menu")
		}
	})
	for done := 0; done < 400 && !stop; done++ {
		if err := o.Run(100_000); err != nil {
			fmt.Println("run error", err)
			break
		}
	}
	type rec struct {
		Lin  string `json:"lin"`
		Ida  string `json:"ida"`
		Old  string `json:"old"`
		New  string `json:"new"`
		CSIP string `json:"cs_ip"`
		Lin2 string `json:"writer_linear"`
		Step uint64 `json:"step"`
	}
	var recs []rec
	writers := map[string]string{}
	if writes != nil {
		for _, w := range *writes {
			lin := 0x1B90 + uint32(w.Off)
			wl := w.IP.Linear()
			recs = append(recs, rec{fmt.Sprintf("%05X", lin), fmt.Sprintf("%05X", lin+0xE470), fmt.Sprintf("%02X", w.Old), fmt.Sprintf("%02X", w.New), fmt.Sprintf("%04X:%04X", w.IP.Seg, w.IP.Off), fmt.Sprintf("%05X", wl), w.Step})
			key := fmt.Sprintf("%05X", wl&^0xFF)
			if _, ok := writers[key]; !ok {
				writers[key] = hex.EncodeToString(o.Bytes(oracle.Far(uint16((wl&^0xFF)>>4), 0), 0x200))
			}
		}
	}
	// 每個 MCB 的擁有者與大小，判斷寫入者屬於哪個程式。
	var chain []string
	seg := uint16(0)
	if first := o.Word(oracle.Far(0, 0)); first == first {
		// DOS 內部 list of lists 不在公開 API；改由 PSP 鏈回推：SF.EXE 的父 PSP。
		seg = entryRegs.DS
	}
	for i := 0; i < 8 && seg != 0; i++ {
		parent := o.Word(oracle.Far(seg, 0x16))
		env := o.Word(oracle.Far(seg, 0x2C))
		chain = append(chain, fmt.Sprintf("PSP %04X parent %04X env %04X", seg, parent, env))
		if parent == seg {
			break
		}
		seg = parent
	}
	b, _ := json.MarshalIndent(map[string]any{
		"schema":     "sf-rust-patch-probe/1",
		"entry_regs": entryRegs,
		"vectors":    vectors,
		"psp_chain":  chain,
		"writes":     recs,
		"writer_pages": writers,
		"exec_log":   o.ExecLog(),
		"steps":      o.Steps(),
	}, "", " ")
	os.WriteFile(filepath.Join(*out, "patch-probe.json"), append(b, '\n'), 0o644)
	fmt.Println("ok writes", len(recs))
}
