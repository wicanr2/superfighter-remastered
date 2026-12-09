// Command trace_rec 以 dosgolem 正常啟動鏈執行原版，依 re/sites.json 錄製 lockstep trace
// （格式 sf-rust-trace/1），供 Rust 重寫版逐同步點比對。
//
// 同步點記錄比較域各區雜湊、DAC 雜湊與顯示幾何；環境讀取點記錄原版當時讀到的值。
// 比較域定義在 re/compare-domain.txt，與 Rust 端共用。輸出只含雜湊與環境值；
// -dump-at 另存指定同步點的完整比較域，含原版 bytes，只能留在 workplace。
//
// -input 指定輸入腳本（sf-rust-input/1，放在 rust-remake/re/inputs/）。腳本指定的同步點
// 記錄快照之後送出按鍵並寫出 K 記錄。INT 9 已由遊戲接管時以 KeyDown／KeyUp 在當下的
// 指令數排入掃描碼，鍵盤中斷在同步點那條指令執行之前送達，錄製器逐一核對；Run 不排
// typematic 重複碼，所以按住期間不會有腳本以外的掃描碼。INT 9 仍是 BIOS 時，按下碼直接
// 以 BIOS 字元放進鍵盤緩衝（Shift 由錄製器追蹤，字母依 Shift 決定大小寫），放開碼與 Shift
// 不產生字元。K 記錄註明 bios 或 int9。
//
// 腳本也可在同步點移動滑鼠（move X Y，dosgolem 的像素座標）或按下、放開滑鼠鍵（press N、
// release N，0 左 1 右 2 中），寫出 M 記錄：序號、這次事件的 INT 33h 事件遮罩（位置沒變的
// 移動為 0）、事件後的游標座標。遊戲以 AX=0Ch 登記的回呼由 dosgolem 排入佇列，在同步點那條指令之前
// 以遠呼叫執行；同一次同步點的滑鼠與鍵盤動作不能混用，免得回呼與 IRQ1 的先後依實作而定。
//
// -coverage 指定 IDA 函式清單時，在每個函式入口計數，結束時另寫 coverage.json：每個命中函式的
// 觸發次數、第一次命中時的 trace 序號與指令數。中斷、滑鼠回呼開始的那一步會連同處理常式的
// 第一道指令一起執行，所以只經由中斷或回呼進入的函式不會被計到。輸出只有位址與計數。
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

// biosStubSeg 是 dosgolem 預設中斷向量所在的段（machine.StubSeg）。INT 9 指向這裡表示
// 沒有程式接管鍵盤，按鍵由 BIOS 放進鍵盤緩衝。
const biosStubSeg = 0x0080

// biosKeys 是 INT 9 仍為 BIOS 時的按鍵模型。dosgolem 在這段期間不送 IRQ1，也不更新
// BDA 的 Shift 旗標，所以由這裡追蹤 Shift，再把 IBM BIOS 鍵盤表的字元放進緩衝。
// 只收錄腳本用得到的鍵；其他掃描碼直接失敗，免得送錯字元而不自知。
type biosKeys struct {
	shift bool
}

var biosNamed = map[uint8]string{
	0x01: "Esc", 0x0E: "Backspace", 0x1C: "Return", 0x39: "Space",
	0x48: "Up", 0x4B: "Left", 0x4D: "Right", 0x50: "Down",
}

var biosLetters = map[uint8]byte{
	0x10: 'Q', 0x11: 'W', 0x12: 'E', 0x13: 'R', 0x14: 'T',
	0x15: 'Y', 0x16: 'U', 0x17: 'I', 0x18: 'O', 0x19: 'P',
	0x1E: 'A', 0x1F: 'S', 0x20: 'D', 0x21: 'F', 0x22: 'G',
	0x23: 'H', 0x24: 'J', 0x25: 'K', 0x26: 'L',
	0x2C: 'Z', 0x2D: 'X', 0x2E: 'C', 0x2F: 'V', 0x30: 'B',
	0x31: 'N', 0x32: 'M',
}

var biosDigits = map[uint8]byte{
	0x02: '1', 0x03: '2', 0x04: '3', 0x05: '4', 0x06: '5',
	0x07: '6', 0x08: '7', 0x09: '8', 0x0A: '9', 0x0B: '0',
}

// key 處理一個掃描碼：Shift（2Ah、36h）只改狀態；其他按下碼放進 BIOS 緩衝；放開碼不產生字元。
func (b *biosKeys) key(o *oracle.Oracle, scan uint8, up bool) {
	if scan == 0x2A || scan == 0x36 {
		b.shift = !up
		return
	}
	if up {
		return
	}
	if name, ok := biosNamed[scan]; ok {
		if err := o.SendKeys(name); err != nil {
			panic(err)
		}
		return
	}
	var ch byte
	if c, ok := biosLetters[scan]; ok {
		ch = c
		if !b.shift {
			ch = c - 'A' + 'a'
		}
	} else if c, ok := biosDigits[scan]; ok && !b.shift {
		ch = c
	} else {
		panic(fmt.Sprintf("掃描碼 %02X（Shift %v）沒有 BIOS 字元對照", scan, b.shift))
	}
	if err := o.TypeKeys(string(rune(ch))); err != nil {
		panic(err)
	}
}

// keyAction 是輸入腳本的一列：第 hit 次記錄同步點 site 之後按下或放開 scan，
// 或是滑鼠動作（mouse 非空：move、press、release）。
type keyAction struct {
	site  uint32
	hit   int
	up    bool
	scan  uint8
	mouse string
	x, y  int
	btn   int
	used  bool
}

func (a keyAction) String() string {
	switch a.mouse {
	case "move":
		return fmt.Sprintf("%05X 第 %d 次 move %d %d", a.site, a.hit, a.x, a.y)
	case "press", "release":
		return fmt.Sprintf("%05X 第 %d 次 %s %d", a.site, a.hit, a.mouse, a.btn)
	}
	return fmt.Sprintf("%05X 第 %d 次 %s %02X", a.site, a.hit, map[bool]string{true: "up", false: "down"}[a.up], a.scan)
}

// 滑鼠回呼返回哨兵（dosgolem machine.StubSeg:CallbackRetOff）。回呼開始的那一步會連同
// 回呼第一道指令一起執行；本作的回呼 104D1h 第一道是 sti，不動堆疊，所以那一步之後
// 堆疊頂端就是這個返回位址。
const (
	callbackRetSeg = 0x0080
	callbackRetOff = 0x0410
)

// parseInput 讀 sf-rust-input/1：首行為格式名，其餘每列「同步點 第幾次 down|up 掃描碼」、
// 「同步點 第幾次 move X Y」或「同步點 第幾次 press|release 鍵號」。位址與掃描碼為十六進位，
// 座標與鍵號為十進位，次數從 1 起算，# 之後為註解。同一同步點的多列依檔案順序送出。
func parseInput(path string) []keyAction {
	raw, err := os.ReadFile(path)
	if err != nil {
		panic(err)
	}
	lines := strings.Split(string(raw), "\n")
	if strings.TrimSpace(lines[0]) != "sf-rust-input/1" {
		panic("輸入腳本不是 sf-rust-input/1")
	}
	var out []keyAction
	for n, line := range lines[1:] {
		if i := strings.IndexByte(line, '#'); i >= 0 {
			line = line[:i]
		}
		f := strings.Fields(line)
		if len(f) == 0 {
			continue
		}
		bad := func(why string) { panic(fmt.Sprintf("輸入腳本第 %d 行：%s", n+2, why)) }
		if len(f) < 4 {
			bad("欄位數")
		}
		hit, err := strconv.Atoi(f[1])
		if err != nil || hit < 1 {
			bad("次數")
		}
		switch f[2] {
		case "move":
			if len(f) != 5 {
				bad("欄位數")
			}
			x, ex := strconv.Atoi(f[3])
			y, ey := strconv.Atoi(f[4])
			if ex != nil || ey != nil || x < 0 || y < 0 {
				bad("座標")
			}
			out = append(out, keyAction{site: hexAddr(f[0]), hit: hit, mouse: "move", x: x, y: y})
			continue
		case "press", "release":
			if len(f) != 4 {
				bad("欄位數")
			}
			b, err := strconv.Atoi(f[3])
			if err != nil || b < 0 || b > 2 {
				bad("滑鼠鍵號")
			}
			out = append(out, keyAction{site: hexAddr(f[0]), hit: hit, mouse: f[2], btn: b})
			continue
		}
		if len(f) != 4 {
			bad("欄位數")
		}
		if f[2] != "down" && f[2] != "up" {
			bad("動作")
		}
		scan, err := strconv.ParseUint(f[3], 16, 8)
		if err != nil || scan == 0 || scan >= 0x80 {
			bad("掃描碼")
		}
		out = append(out, keyAction{site: hexAddr(f[0]), hit: hit, up: f[2] == "up", scan: uint8(scan)})
	}
	return out
}

// parseAssist 解析 -assist（與 sf-game 的 Assist::parse 相同）。
func parseAssist(spec string) (lockP1 bool, p2Min uint16) {
	for _, item := range strings.Split(spec, ",") {
		switch k, v, ok := strings.Cut(item, "="); {
		case item == "":
		case !ok && k == "lock-p1":
			lockP1 = true
		case ok && k == "p2-min":
			n, err := strconv.ParseUint(v, 10, 16)
			if err != nil || n == 0 {
				panic("通關輔助 p2-min 不對：" + item)
			}
			p2Min = uint16(n)
		default:
			panic("未知的通關輔助設定：" + item)
		}
	}
	return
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
	stopAt := flag.String("stop-at", "102CA", "到達這些同步點之一後停止，以逗號分隔；寫成 SITE:N 時在第 N 次記錄後停止")
	budget := flag.Uint64("budget", 400_000_000, "最多執行指令數")
	dumpAt := flag.Int("dump-at", -1, "另存此序號同步點的完整比較域")
	input := flag.String("input", "", "輸入腳本（sf-rust-input/1），在指定同步點按下或放開鍵")
	coverage := flag.String("coverage", "", "IDA 函式清單 JSON；給定時記錄函式入口覆蓋率到 coverage.json")
	assist := flag.String("assist", "", "通關輔助（規格 055，原版沒有）：lock-p1、p2-min=N，以逗號分隔；寫進 meta assist")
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
	var script []keyAction
	if *input != "" {
		script = parseInput(*input)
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
	if *input != "" {
		fmt.Fprintln(w, "meta input_sha256", fileSHA(*input))
	}
	lockP1, p2Min := parseAssist(*assist)
	if *assist != "" {
		fmt.Fprintln(w, "meta assist", *assist)
	}

	started, stop := false, false
	seq := 0
	// stopSites 的值是第幾次記錄後停止。
	stopSites := map[uint32]int{}
	for _, s := range strings.Split(*stopAt, ",") {
		site, n, ok := strings.Cut(s, ":")
		stopSites[hexAddr(site)] = 1
		if ok {
			v, err := strconv.Atoi(n)
			if err != nil || v < 1 {
				panic("-stop-at 次數不對：" + s)
			}
			stopSites[hexAddr(site)] = v
		}
	}
	stopHit := ""
	hits := map[uint32]int{}
	var bios biosKeys

	// hook 在指令執行前觸發。若那一步改送 IRQ0／IRQ1，指令沒有執行，IRET 回到同一位址時
	// hook 會再觸發一次。觸發後的下一步以 step guard 比較中斷計數來分辨：
	// 同步點保留第一次觸發（快照在中斷之前，與 Rust 版在同步點處理事件的順序相同），
	// 略過 IRET 回來的那一次；讀取點丟掉被搶先的那次，以真正執行時的值為準。
	// 滑鼠回呼也會搶先：回呼開始時堆疊頂端是返回哨兵，回呼結束後回到同一位址，處理方式
	// 與中斷相同。沒有週期遠呼叫，所以非同步來源只有 IRQ0、IRQ1 與滑鼠回呼。
	type pendingHook struct {
		lin        uint32
		sync       bool
		read       string
		irq0, irq1 uint64
	}
	var pend pendingHook
	resume, resumeSet := uint32(0), false
	expectIRQ1 := uint64(0)
	irqs := func(o *oracle.Oracle) (uint64, uint64) {
		t, _, _ := o.TimerHealth()
		return t, o.IRQ1Delivered()
	}
	var guard func(o *oracle.Oracle) error
	guard = func(o *oracle.Oracle) error {
		o.SetStepGuard(nil)
		t, k := irqs(o)
		r := o.Regs()
		callback := o.Word(oracle.Far(r.SS, r.SP)) == callbackRetOff && o.Word(oracle.Far(r.SS, r.SP+2)) == callbackRetSeg
		if callback && !pend.sync {
			return fmt.Errorf("滑鼠回呼在讀取點 %05X 搶先", pend.lin+idaToLin)
		}
		if t != pend.irq0 || k != pend.irq1 || callback {
			if pend.sync {
				resume, resumeSet = pend.lin, true
			}
			return nil
		}
		if pend.read != "" {
			fmt.Fprintf(w, "R %d %s\n", seq, pend.read)
			seq++
		}
		if k < expectIRQ1 {
			return fmt.Errorf("按鍵沒有在同步點 %05X 的指令之前送達：IRQ1 %d／%d", pend.lin+idaToLin, k, expectIRQ1)
		}
		return nil
	}
	arm := func(o *oracle.Oracle, lin uint32, sync bool, read string) {
		t, k := irqs(o)
		pend = pendingHook{lin: lin, sync: sync, read: read, irq0: t, irq1: k}
		o.SetStepGuard(guard)
	}

	for _, s := range sites.Sync {
		site, what := hexAddr(s.Site), s.What
		lin := site - idaToLin
		o.OnCall(at(site), func(o *oracle.Oracle) {
			if stop {
				return
			}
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
			if resumeSet && resume == lin {
				resumeSet = false
				arm(o, lin, true, "")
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
			hits[site]++
			if n := stopSites[site]; n > 0 && hits[site] >= n {
				stopHit = fmt.Sprintf("%05X", site)
				if n > 1 {
					stopHit += fmt.Sprintf(":%d", n)
				}
				stop = true
				return
			}
			kinds := map[bool]bool{}
			for i := range script {
				a := &script[i]
				if a.used || a.site != site || a.hit != hits[site] {
					continue
				}
				a.used = true
				kinds[a.mouse != ""] = true
				if len(kinds) > 1 {
					panic(fmt.Sprintf("同步點 %05X 第 %d 次同時有滑鼠與鍵盤動作", site, hits[site]))
				}
				if a.mouse != "" {
					var mask uint16
					switch a.mouse {
					case "move":
						x0, y0 := o.Mouse()
						if err := o.MoveMouse(a.x, a.y); err != nil {
							panic(err)
						}
						if x1, y1 := o.Mouse(); x1 != x0 || y1 != y0 {
							mask = 1
						}
					case "press":
						o.PressButton(a.btn)
						mask = 1 << (1 + 2*a.btn)
					case "release":
						o.ReleaseButton(a.btn)
						mask = 1 << (2 + 2*a.btn)
					}
					x, y := o.Mouse()
					fmt.Fprintf(w, "M %d %04X %d %d\n", seq, mask, x, y)
					seq++
					continue
				}
				code := a.scan
				if a.up {
					code |= 0x80
				}
				target := "int9"
				if o.Word(oracle.Far(0, 9*4+2)) == biosStubSeg {
					// INT 9 仍是 BIOS：dosgolem 不送 IRQ1，按下碼直接以 BIOS 的字元放進
					// 0040:001Eh 環形緩衝，放開碼不產生字元。
					target = "bios"
					bios.key(o, a.scan, a.up)
				} else {
					if a.up {
						o.KeyUp(a.scan)
					} else {
						o.KeyDown(a.scan)
					}
					expectIRQ1++
				}
				fmt.Fprintf(w, "K %d %02X %s\n", seq, code, target)
				seq++
			}
			arm(o, lin, true, "")
		})
	}
	for _, r := range sites.Reads {
		site, kind, values := hexAddr(r.Site), r.Kind, r.Values
		hook := site
		if r.Capture == "after" {
			hook = hexAddr(r.After)
		}
		o.OnCall(at(hook), func(o *oracle.Oracle) {
			if !started || stop {
				return
			}
			var vs []string
			for _, v := range values {
				vs = append(vs, fmt.Sprintf("%04X", capture(o, v)))
			}
			arm(o, hook-idaToLin, false, fmt.Sprintf("%05X %s %s", site, kind, strings.Join(vs, " ")))
		})
	}

	// 通關輔助（規格 055）：與練習模式同一位置（15C95h 受擊方 P1、15C1Ch 受擊方 P2），在
	// `add cx, [16A0h／16A2h]` 之前改這次的傷害。中斷搶先時同一位址會再觸發一次，兩條規則都冪等。
	if lockP1 {
		o.OnCall(at(0x15C95), func(o *oracle.Oracle) {
			if started && !stop && o.Regs().CX != 0 {
				o.SetRegs(oracle.CallRegs{CX: 0, SetCX: true})
			}
		})
	}
	if p2Min > 0 {
		o.OnCall(at(0x15C1C), func(o *oracle.Oracle) {
			if cx := o.Regs().CX; started && !stop && cx != 0 && cx < p2Min {
				o.SetRegs(oracle.CallRegs{CX: p2Min, SetCX: true})
			}
		})
	}

	// 覆蓋率 hook 掛在同步點之後，進入點 10793h 的 started 先由同步點設好。
	type covHit struct {
		Count     uint64 `json:"count"`
		FirstSeq  int    `json:"first_seq"`
		FirstStep uint64 `json:"first_step"`
	}
	cov := map[string]*covHit{}
	covFunctions := 0
	if *coverage != "" {
		raw, err := os.ReadFile(*coverage)
		if err != nil {
			panic(err)
		}
		var inv struct {
			Functions []struct {
				Start uint32 `json:"start"`
			} `json:"functions"`
		}
		if err := json.Unmarshal(raw, &inv); err != nil {
			panic(err)
		}
		covFunctions = len(inv.Functions)
		for _, fn := range inv.Functions {
			key := fmt.Sprintf("%05X", fn.Start)
			o.OnCall(at(fn.Start), func(o *oracle.Oracle) {
				if !started || stop {
					return
				}
				h := cov[key]
				if h == nil {
					h = &covHit{FirstSeq: seq, FirstStep: o.Steps()}
					cov[key] = h
				}
				h.Count++
			})
		}
	}

	reason := "budget"
	for done := uint64(0); done < *budget; done += 100_000 {
		if err := o.Run(100_000); err != nil {
			reason = "error: " + err.Error()
			break
		}
		if stop {
			reason = "stop-at " + stopHit
			break
		}
	}
	fmt.Fprintf(w, "END %d %s\n", o.Steps(), reason)
	w.Flush()
	f.Close()
	if *coverage != "" {
		result := map[string]any{
			"schema":           "sf-rust-coverage/2",
			"inventory_sha256": fileSHA(*coverage),
			"function_count":   covFunctions,
			"end":              fmt.Sprintf("%d %s", o.Steps(), reason),
			"hits":             cov,
		}
		b, _ := json.MarshalIndent(result, "", " ")
		if err := os.WriteFile(filepath.Join(*out, "coverage.json"), append(b, '\n'), 0o644); err != nil {
			panic(err)
		}
	}
	for _, a := range script {
		if !a.used {
			fmt.Fprintf(os.Stderr, "輸入腳本未用到：%s\n", a)
			os.Exit(1)
		}
	}
	fmt.Println("ok", seq, reason)
}
