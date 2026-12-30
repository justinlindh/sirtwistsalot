// Runs the Pico's program in the emulator, as a test on the other end of a pipe says. Goes into the emulator's
// own source, as a program of its own. One command per line on the input:
//
//	pin N 0|1      what is wired to a pin drives it
//	adc N VALUE    a voltage, as the ADC would read it
//	uart HEX       bytes from the Pi, which arrive at the speed of the wire
//	run CYCLES     lets time pass
//	jump HEX       the processor goes on somewhere else
//	poke HEX HEX   changes a halfword of RAM
//	fault          the processor finds a fault where it is
//	usb HEX        somebody types on the computer at the USB plug
//	reset          the chip starts anew, with its flash as it is
//	erase HEX N    OpenOCD empties N bytes of flash from this place on
//	flash HEX HEX  and writes there. Bits only go from 1 to 0, as in the real one
//	quit
//
// After run and reset come lines of output: "e CYCLE PIN LEVEL" for each edge, "u CYCLE HEX" for each byte to the
// Pi, "c CYCLE HEX" for text to the USB plug, and at the end ". CYCLE BOOTS LONGEST_ROUND LOWEST_STACK WRITES ERASES".
package main

import (
	"bufio"
	"bytes"
	"debug/elf"
	"encoding/hex"
	"fmt"
	"log"
	"os"
	"strconv"
	"strings"

	"github.com/akhenakh/rp2350sim/internal/rp2350"
)

const (
	enable       = 17
	cyclesPerBit = 150e6 / 921600
)

type wire struct {
	chip *rp2350.Chip
	out  *bufio.Writer
}

func (w *wire) TX(b byte) { fmt.Fprintf(w.out, "u %d %02x\n", w.chip.Cycles, b) }
func (w *wire) Reset()    {}

func number(s string, base int) uint64 {
	n, err := strconv.ParseUint(s, base, 64)
	if err != nil {
		log.Fatal(err)
	}
	return n
}

// The chip's own boot program isn't part of the emulator. Like that one, this starts nothing without an image block
// within the first 4 KB.
func startable(flash []byte) bool {
	begin := bytes.Index(flash[:4096], []byte{0xd3, 0xde, 0xff, 0xff})
	return begin >= 0 && begin%4 == 0 && bytes.Contains(flash[begin:begin+640], []byte{0x79, 0x35, 0x12, 0xab})
}

func main() {
	file, err := elf.Open(os.Args[1])
	if err != nil {
		log.Fatal(err)
	}
	chip := rp2350.New()
	for _, p := range file.Progs {
		if p.Type == elf.PT_LOAD && p.Filesz > 0 {
			data := make([]byte, p.Filesz)
			if _, err := p.ReadAt(data, 0); err != nil {
				log.Fatal(err)
			}
			copy(chip.Flash[p.Paddr-0x10000000:], data)
		}
	}
	out := bufio.NewWriter(os.Stdout)
	defer out.Flush()
	chip.AttachUART(0, &wire{chip, out})
	chip.SetUSBCDC(func(text []byte) { fmt.Fprintf(out, "c %d %x\n", chip.Cycles, text) })
	chip.Pins.EnableExtPullUp(enable)
	var levels [29]bool
	edge := func(pin int, level bool) {
		if pin > 1 && pin < len(levels) && levels[pin] != level {
			levels[pin] = level
			fmt.Fprintf(out, "e %d %d %t\n", chip.Cycles, pin, level)
		}
	}
	chip.Pins.AddChangeListener(edge)
	// What is wired to the pins outlasts a reset, and no listener hears that the pins float.
	wired := map[int]bool{}
	started := func() {
		chip.MarkPowerOn()
		chip.Rewound()
		for pin, level := range wired {
			chip.Pins.SetExternal(pin, level)
		}
		for pin := range levels {
			edge(pin, chip.Pins.Level(pin))
		}
	}
	start := func() {
		chip.Forget()
		chip.Boot()
		started()
	}
	start()

	var toPico []byte
	var nextByte float64
	// Rounds of the main loop count from the second one since a start.
	fed, fedAt := uint64(0), uint64(0)
	in := bufio.NewScanner(os.Stdin)
	in.Buffer(nil, 1<<20)
	for in.Scan() {
		word := strings.Fields(in.Text())
		switch word[0] {
		case "pin":
			pin := int(number(word[1], 10))
			wired[pin] = word[2] == "1"
			chip.Pins.SetExternal(pin, wired[pin])
		case "adc":
			chip.SetADC(int(number(word[1], 10)), uint16(number(word[2], 10)))
		case "uart":
			data, err := hex.DecodeString(word[1])
			if err != nil {
				log.Fatal(err)
			}
			toPico = append(toPico, data...)
			nextByte = max(nextByte, float64(chip.Cycles)+10*cyclesPerBit)
		case "jump":
			chip.CPU0.R[15] = uint32(number(word[1], 16))
		case "fault":
			chip.CPU0.Exception(3)
		case "usb":
			data, err := hex.DecodeString(word[1])
			if err != nil {
				log.Fatal(err)
			}
			chip.SendUSBCDC(data)
		case "poke":
			chip.Write16(uint32(number(word[1], 16)), uint16(number(word[2], 16)))
		case "reset":
			start()
			toPico, nextByte, fedAt = nil, 0, 0
		case "erase":
			from := number(word[1], 16)
			for i := range chip.Flash[from : from+number(word[2], 10)] {
				chip.Flash[from+uint64(i)] = 0xff
			}
		case "flash":
			data, err := hex.DecodeString(word[2])
			if err != nil {
				log.Fatal(err)
			}
			from := number(word[1], 16)
			for i, b := range data {
				chip.Flash[from+uint64(i)] &= b
			}
		case "quit":
			return
		case "run":
			if !startable(chip.Flash[:]) {
				fmt.Fprintf(out, ". %d %d 0 ffffffff 0 0\n", chip.Cycles, chip.BootCount())
				out.Flush()
				break
			}
			lowest := chip.CPU0.R[13]
			longest := uint64(0)
			for end := number(word[1], 10); end > 0; end-- {
				if len(toPico) > 0 && float64(chip.Cycles) >= nextByte {
					chip.SendUART(0, toPico[:1])
					toPico = toPico[1:]
					nextByte += 10 * cyclesPerBit
				}
				before := chip.Cycles
				chip.Step()
				if chip.Cycles < before {
					toPico, nextByte, fedAt = nil, 0, 0
					started()
				}
				lowest = min(lowest, chip.CPU0.R[13])
				if n := chip.WatchdogLoads(); n != fed {
					if fedAt > 0 {
						longest = max(longest, chip.Cycles-fedAt)
					}
					fed, fedAt = n, chip.Cycles
				}
			}
			programs, erases := chip.Nor()
			fmt.Fprintf(out, ". %d %d %d %x %d %d\n", chip.Cycles, chip.BootCount(), longest, lowest, programs, erases)
			if chip.Halted {
				fmt.Fprintf(os.Stderr, "The processor has halted: %s\n", chip.DescribeUnhandled())
			}
			out.Flush()
		}
	}
}
