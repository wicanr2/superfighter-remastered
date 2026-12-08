// Command trace_rec 以 dosgolem 正常啟動鏈執行原版，依 re/sites.json 錄製 lockstep trace
// （格式 sf-rust-trace/1），供 Rust 重寫版逐同步點比對。
//
// 同步點記錄比較域各區雜湊、DAC 雜湊與顯示幾何；環境讀取點記錄原版當時讀到的值。
// 比較域定義在 re/compare-domain.txt，與 Rust 端共用。輸出只含雜湊與環境值；
// -dump-at 另存指定同步點的完整比較域，含原版 bytes，只能留在 workplace。
package main

import (
	"bufio"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"flag"
	"fmt"
	"hash/fnv"
	"os"
	"path/filepath"
	"strconv"
	"strings"

	"github.com/wicanr2/dosgolem/oracle"
)

const (
	codeSeg   = 0x01b9
	idaToLin  = 0xE470 // IDA 線性 - runtime 線性
	imageLin  = 0x1B90
	imageSize = 60190
)

type span struct {
	lo, hi uint32
	name   string
}

type domain struct {
	include []span
	exclude []span
}

func parseDomain(path string) domain {
	raw, err := os.ReadFile(path)
	if err != nil {
		panic(err)
	}
	var d domain
	for _, line := range strings.Split(string(raw), "\n") {
		if i := strings.IndexByte(line, '#'); i >= 0 {
			line = line[:i]
		}
		f := strings.Fields(line)
		if len(f) == 0 {
			continue
		}
		lo, _ := strconv.ParseUint(f[1], 16, 32)
		hi, _ := strconv.ParseUint(f[2], 16, 32)
		s := span{uint32(lo), uint32(hi), ""}
		switch f[0] {
		case "include":
			s.name = f[3]
			d.include = append(d.include, s)
		case "exclude":
			d.exclude = append(d.exclude, s)
		default:
			panic("比較域未知指令：" + f[0])
		}
	}
	return d
}

// region 取出一個 include 區間，exclude 內的 byte 以 0 代入。
func (d domain) region(o *oracle.Oracle, s span) []byte {
	b := o.Bytes(oracle.Far(uint16(s.lo>>4), uint16(s.lo&15)), int(s.hi-s.lo))
	out := make([]byte, len(b))
	copy(out, b)
	for _, e := range d.exclude {
		for a := max(e.lo, s.lo); a < min(e.hi, s.hi); a++ {
			out[a-s.lo] = 0
		}
	}
	return out
}

func fnv64(b []byte) uint64 {
	h := fnv.New64a()
	h.Write(b)
	return h.Sum64()
}

func dac(o *oracle.Oracle) []byte {
	p := o.Palette()
	out := make([]byte, 0, 768)
	for i := 0; i < 256; i++ {
		for ch := 0; ch < 3; ch++ {
			out = append(out, p[i][ch]>>2)
		}
	}
	return out
}

// display 為 [模式, 有效, 起點 lo, hi, 列距 lo, hi, 高度 lo, hi]，公式同 dosgolem LinearScanout。
func display(o *oracle.Oracle) []byte {
	out := []byte{o.VideoMode() & 0x7f, 0, 0, 0, 0, 0, 0, 0}
	if s, err := o.LinearScanout(); err == nil {
		out[1] = 1
		out[2], out[3] = byte(s.StartByte), byte(s.StartByte>>8)
		out[4], out[5] = byte(s.PitchByte), byte(s.PitchByte>>8)
		out[6], out[7] = byte(s.Height), byte(s.Height>>8)
	}
	return out
}

type siteFile struct {
	Sync []struct {
		Site string `json:"site"`
		What string `json:"what"`
	} `json:"sync"`
	Reads []struct {
		Site    string   `json:"site"`
		Kind    string   `json:"kind"`
		Capture string   `json:"capture"`
		After   string   `json:"after"`
		Values  []string `json:"values"`
	} `json:"reads"`
}

func hexAddr(s string) uint32 {
	v, err := strconv.ParseUint(s, 16, 32)
	if err != nil {
		panic(err)
	}
	return uint32(v)
}

// at 把 IDA 線性位址換成 hook 用的位址。
func at(ida uint32) oracle.Addr {
	return oracle.Far(codeSeg, uint16(ida-0x10000))
}

func capture(o *oracle.Oracle, spec string) uint16 {
	r := o.Regs()
	switch spec {
	case "AL":
		return r.AX & 0xff
	case "AX":
		return r.AX
	case "BX":
		return r.BX
	case "CX":
		return r.CX
	case "DX":
		return r.DX
	case "ES":
		return r.ES
	}
	f := strings.Split(spec, ":")
	seg, off := uint16(hexAddr(f[1])), uint16(hexAddr(f[2]))
	switch f[0] {
	case "mem8":
		return uint16(o.Byte(oracle.Far(seg, off)))
	case "mem16":
		return o.Word(oracle.Far(seg, off))
	}
	panic("未知取值：" + spec)
}

func fileSHA(path string) string {
	b, err := os.ReadFile(path)
	if err != nil {
		panic(err)
	}
	s := sha256.Sum256(b)
	return hex.EncodeToString(s[:])
}

func main() {
	root := flag.String("root", "/orig", "原版目錄（唯讀）")
	out := flag.String("out", "", "輸出目錄")
	scratch := flag.String("scratch", "", "可寫暫存目錄")
	re := flag.String("re", "/project/rust-remake/re", "sites.json 與 compare-domain.txt 所在目錄")
	stopAt := flag.String("stop-at", "102CA", "第一次到達此同步點後停止")
	budget := flag.Uint64("budget", 400_000_000, "最多執行指令數")
	dumpAt := flag.Int("dump-at", -1, "另存此序號同步點的完整比較域")
	flag.Parse()
	if *out == "" || *scratch == "" {
		panic("需要 -out 與 -scratch")
	}
	dom := parseDomain(filepath.Join(*re, "compare-domain.txt"))
	var sites siteFile
	raw, err := os.ReadFile(filepath.Join(*re, "sites.json"))
	if err != nil {
		panic(err)
	}
	if err := json.Unmarshal(raw, &sites); err != nil {
		panic(err)
	}

	o, err := oracle.LoadProgram(filepath.Join(*root, "NOKEY.EXE"), *root, " /y")
	if err != nil {
		panic(err)
	}
	o.SetScratch(*scratch)
	o.Enqueue("SF.COM", "")

	f, err := os.Create(filepath.Join(*out, "trace.txt"))
	if err != nil {
		panic(err)
	}
	w := bufio.NewWriter(f)
	fmt.Fprintln(w, "sf-rust-trace/1")
	fmt.Fprintln(w, "meta sf_exe_sha256", fileSHA(filepath.Join(*root, "SF.EXE")))
	fmt.Fprintln(w, "meta sites_sha256", fileSHA(filepath.Join(*re, "sites.json")))
	fmt.Fprintln(w, "meta domain_sha256", fileSHA(filepath.Join(*re, "compare-domain.txt")))

	started, stop := false, false
	seq := 0
	stopSite := hexAddr(*stopAt)
	for _, s := range sites.Sync {
		site, what := hexAddr(s.Site), s.What
		o.OnCall(at(site), func(o *oracle.Oracle) {
			if site == 0x10793 && !started {
				started = true
				// 進入點時比較域內、映像之外的非零初值（前一個程式留下的 bytes）。
				for _, s := range dom.include {
					b := dom.region(o, s)
					for i := 0; i < len(b); i++ {
						lin := s.lo + uint32(i)
						if b[i] == 0 || (lin >= imageLin && lin < imageLin+imageSize) {
							continue
						}
						j := i
						for j < len(b) && b[j] != 0 {
							j++
						}
						fmt.Fprintf(w, "I %05X %s\n", lin, hex.EncodeToString(b[i:j]))
						i = j
					}
				}
			}
			if !started {
				return
			}
			var hs []string
			for _, s := range dom.include {
				b := dom.region(o, s)
				hs = append(hs, fmt.Sprintf("%016x", fnv64(b)))
				if seq == *dumpAt {
					os.WriteFile(filepath.Join(*out, fmt.Sprintf("dump-%d-%s.bin", seq, s.name)), b, 0o644)
				}
			}
			d := dac(o)
			if seq == *dumpAt {
				os.WriteFile(filepath.Join(*out, fmt.Sprintf("dump-%d-dac.bin", seq)), d, 0o644)
			}
			fmt.Fprintf(w, "S %d %05X %s %d %s %016x %s\n", seq, site, what, o.Steps(), strings.Join(hs, " "), fnv64(d), hex.EncodeToString(display(o)))
			seq++
			if site == stopSite {
				stop = true
			}
		})
	}
	for _, r := range sites.Reads {
		site, kind, values := hexAddr(r.Site), r.Kind, r.Values
		hook := site
		if r.Capture == "after" {
			hook = hexAddr(r.After)
		}
		o.OnCall(at(hook), func(o *oracle.Oracle) {
			if !started {
				return
			}
			var vs []string
			for _, v := range values {
				vs = append(vs, fmt.Sprintf("%04X", capture(o, v)))
			}
			fmt.Fprintf(w, "R %d %05X %s %s\n", seq, site, kind, strings.Join(vs, " "))
			seq++
		})
	}

	reason := "budget"
	for done := uint64(0); done < *budget; done += 100_000 {
		if err := o.Run(100_000); err != nil {
			reason = "error: " + err.Error()
			break
		}
		if stop {
			reason = "stop-at " + *stopAt
			break
		}
	}
	fmt.Fprintf(w, "END %d %s\n", o.Steps(), reason)
	w.Flush()
	f.Close()
	fmt.Println("ok", seq, reason)
}
