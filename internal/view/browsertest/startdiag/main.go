// Command startdiag measures how long Chrome takes to start, as TestMain
// starts it. It is temporary scaffolding, deleted before the merge.
package main

import (
	"bufio"
	"bytes"
	"context"
	"flag"
	"fmt"
	"os"
	"strings"
	"sync"
	"time"

	"github.com/chromedp/chromedp"
)

type timed struct {
	chromedp.Allocator
	d time.Duration
}

func (t *timed) Allocate(ctx context.Context, opts ...chromedp.BrowserOption) (*chromedp.Browser, error) {
	t0 := time.Now()
	b, err := t.Allocator.Allocate(ctx, opts...)
	t.d = time.Since(t0)
	return b, err
}

// stamped keeps the browser's output, each line with the time since t0.
type stamped struct {
	mu    sync.Mutex
	t0    time.Time
	first time.Duration
	buf   bytes.Buffer
}

func (s *stamped) Write(p []byte) (int, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	d := time.Since(s.t0)
	if s.first == 0 {
		s.first = d
	}
	sc := bufio.NewScanner(bytes.NewReader(p))
	sc.Buffer(make([]byte, 1<<20), 1<<20)
	for sc.Scan() {
		line := sc.Text()
		if len(line) > 220 {
			line = line[:220]
		}
		fmt.Fprintf(&s.buf, "  +%6.2fs %s\n", d.Seconds(), line)
	}
	return len(p), nil
}

// readSectors is what the disk dev has read since boot, in 512-byte sectors,
// and the milliseconds it spent reading.
func readSectors(dev string) (sectors, ms int64) {
	data, err := os.ReadFile("/proc/diskstats")
	if err != nil {
		return -1, -1
	}
	for _, l := range strings.Split(string(data), "\n") {
		f := strings.Fields(l)
		if len(f) > 6 && f[2] == dev {
			fmt.Sscan(f[5], &sectors)
			fmt.Sscan(f[6], &ms)
		}
	}
	return sectors, ms
}

var disk = flag.String("disk", "nvme0n1", "the disk whose reads are counted")

func start(i int, logs bool) {
	s0, ms0 := readSectors(*disk)
	defer func() {
		s1, ms1 := readSectors(*disk)
		fmt.Printf("STARTDIAG start=%d disk_read=%.1fMB disk_read_ms=%d\n", i, float64(s1-s0)*512/1e6, ms1-ms0)
	}()
	out := &stamped{}
	opts := append(chromedp.DefaultExecAllocatorOptions[:], chromedp.NoSandbox,
		chromedp.StartTimeout(5*time.Minute), chromedp.CombinedOutput(out))
	if logs {
		opts = append(opts, chromedp.Flag("enable-logging", "stderr"), chromedp.Flag("v", "1"))
	}
	actx, cancelAlloc := chromedp.NewExecAllocator(context.Background(), opts...)
	ta := &timed{Allocator: chromedp.FromContext(actx).Allocator}
	tctx, cancelT := chromedp.NewAllocatorContext(actx, ta)
	ctx, cancel := chromedp.NewContext(tctx)
	out.mu.Lock()
	out.t0 = time.Now()
	out.mu.Unlock()
	t0 := time.Now()
	err := chromedp.Do(ctx)
	total := time.Since(t0)
	cancel()
	cancelT()
	cancelAlloc()
	out.mu.Lock()
	defer out.mu.Unlock()
	fmt.Printf("STARTDIAG start=%d allocate=%.2fs run=%.2fs firstoutput=%.2fs err=%v\n", i, ta.d.Seconds(), total.Seconds(), out.first.Seconds(), err)
	lines := strings.Split(strings.TrimRight(out.buf.String(), "\n"), "\n")
	fmt.Printf("  gaps of 0.5s or more in the output:\n")
	prev, prevLine := 0.0, "(start)"
	for _, l := range lines {
		var at float64
		if _, err := fmt.Sscanf(strings.TrimSpace(l), "+%fs", &at); err != nil {
			continue
		}
		if at-prev >= 0.5 {
			fmt.Printf("  GAP %.2fs\n    before: %s\n    after:  %s\n", at-prev, prevLine, l)
		}
		prev, prevLine = at, l
	}
	if len(lines) > 1500 {
		fmt.Printf("  (%d lines of output, the first 1500 shown)\n", len(lines))
		lines = lines[:1500]
	}
	fmt.Println(strings.Join(lines, "\n"))
}

func main() {
	n := flag.Int("n", 3, "how many starts, one after another")
	logs := flag.Bool("log", false, "Chrome's verbose log on the first start")
	flag.Parse()
	for i := range *n {
		start(i, *logs && i == 0)
	}
	_ = os.Stdout.Sync()
}
