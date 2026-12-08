// Command coverage_probe 以 dosgolem 正常啟動鏈執行原版，在 IDA 清單每個函式入口掛
// hook，分階段記錄命中次數與第一次命中的指令數。用來決定 Rust 重寫各階段的翻譯範圍。
//
// 階段：boot（進入點到第一次標題選單 01B9:0634）、title_idle（標題不送輸入）。
// 輸出只有位址與計數，不含原版 bytes。
package main

import (
	"encoding/json"
	"flag"
	"fmt"
	"os"
	"path/filepath"
	"sort"

	"github.com/wicanr2/dosgolem/oracle"
)

const codeSeg = 0x01b9

type inventory struct {
	Functions []struct {
		Start uint32 `json:"start"`
		Name  string `json:"name"`
	} `json:"functions"`
}

type hit struct {
	Count     uint64 `json:"count"`
	FirstStep uint64 `json:"first_step"`
}

func main() {
	root := flag.String("root", "/orig", "原版目錄（唯讀）")
	out := flag.String("out", "", "輸出目錄")
	scratch := flag.String("scratch", "", "可寫暫存目錄")
	inv := flag.String("inventory", "", "IDA 清單 JSON")
	idle := flag.Uint64("idle", 120_000_000, "標題畫面不送輸入的指令數")
	flag.Parse()
	if *out == "" || *scratch == "" || *inv == "" {
		panic("需要 -out、-scratch 與 -inventory")
	}
	raw, err := os.ReadFile(*inv)
	if err != nil {
		panic(err)
	}
	var list inventory
	if err := json.Unmarshal(raw, &list); err != nil {
		panic(err)
	}
	o, err := oracle.LoadProgram(filepath.Join(*root, "NOKEY.EXE"), *root, " /y")
	if err != nil {
		panic(err)
	}
	o.SetScratch(*scratch)
	o.Enqueue("SF.COM", "")

	phase := "pre_entry"
	hits := map[string]map[string]*hit{}
	names := map[string]string{}
	for _, f := range list.Functions {
		key := fmt.Sprintf("%05X", f.Start)
		names[key] = f.Name
		o.OnCall(oracle.Far(codeSeg, uint16(f.Start-0x10000)), func(o *oracle.Oracle) {
			m := hits[phase]
			if m == nil {
				m = map[string]*hit{}
				hits[phase] = m
			}
			h := m[key]
			if h == nil {
				h = &hit{FirstStep: o.Steps()}
				m[key] = h
			}
			h.Count++
		})
	}
	marks := map[string]uint64{}
	o.OnCall(oracle.Far(codeSeg, 0x0793), func(o *oracle.Oracle) {
		if phase == "pre_entry" {
			phase = "boot"
			marks["entry"] = o.Steps()
		}
	})
	o.OnCall(oracle.Far(codeSeg, 0x0634), func(o *oracle.Oracle) {
		if phase == "boot" {
			phase = "title_idle"
			marks["title"] = o.Steps()
		}
	})
	var runErr string
	for done := uint64(0); done < 400_000_000; done += 1_000_000 {
		if phase == "title_idle" && o.Steps() >= marks["title"]+*idle {
			break
		}
		if err := o.Run(1_000_000); err != nil {
			runErr = err.Error()
			break
		}
	}
	summary := map[string]int{}
	for p, m := range hits {
		summary[p] = len(m)
	}
	var never []string
	for key := range names {
		seen := false
		for _, m := range hits {
			if m[key] != nil {
				seen = true
			}
		}
		if !seen {
			never = append(never, key)
		}
	}
	sort.Strings(never)
	result := map[string]any{
		"schema":         "sf-rust-coverage/1",
		"steps":          o.Steps(),
		"marks":          marks,
		"run_error":      runErr,
		"function_count": len(names),
		"distinct_hit":   summary,
		"hits":           hits,
		"never_hit":      never,
		"names":          names,
		"steps_per_tick": o.StepsPerTick(),
		"timer_hz":       o.TimerHz(),
	}
	b, _ := json.MarshalIndent(result, "", " ")
	if err := os.WriteFile(filepath.Join(*out, "coverage.json"), append(b, '\n'), 0o644); err != nil {
		panic(err)
	}
	fmt.Println("ok", o.Steps(), summary, len(never), runErr)
}
