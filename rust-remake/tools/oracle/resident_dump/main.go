// Command resident_dump 在 SF.EXE 進入點與標題選單入口，存下 SF.EXE 映像以下的記憶體
// （NOKEY.EXE 常駐部分與解密後的 SF.COM），供 IDA 反組譯。輸出為原版衍生 bytes，只留 workplace。
package main

import (
	"flag"
	"fmt"
	"os"
	"path/filepath"

	"github.com/wicanr2/dosgolem/oracle"
)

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
	done := map[string]bool{}
	dump := func(label string) {
		if done[label] {
			return
		}
		done[label] = true
		b := o.Bytes(oracle.Far(0, 0), 0x1B90)
		os.WriteFile(filepath.Join(*out, label+"-low.bin"), b, 0o644)
		fmt.Println("dumped", label, o.Steps())
	}
	stop := false
	o.OnCall(oracle.Far(0x01b9, 0x0793), func(o *oracle.Oracle) { dump("entry") })
	o.OnCall(oracle.Far(0x01b9, 0x02CA), func(o *oracle.Oracle) {
		if done["entry"] {
			dump("title")
			stop = true
		}
	})
	for i := 0; i < 400 && !stop; i++ {
		if err := o.Run(100_000); err != nil {
			fmt.Println("run error", err)
			break
		}
	}
}
