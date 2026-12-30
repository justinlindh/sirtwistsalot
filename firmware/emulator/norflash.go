// The flash chip on the RP2350's direct bus, as far as the Pico's program uses it. Goes into the emulator's own
// package.

package rp2350

const (
	norProgramCycles = 700 * 150         // 0.7 ms
	norEraseCycles   = 45 * 1000 * 150   // 45 ms
)

type norFlash struct {
	command   []byte
	selected  bool
	enabled   bool
	busyUntil uint64
	Programs  uint64
	Erases    uint64
}

// The address of a command, once it has arrived.
func (n *norFlash) address() uint32 {
	return uint32(n.command[1])<<16 | uint32(n.command[2])<<8 | uint32(n.command[3])
}

func (n *norFlash) swap(c *Chip, in byte) byte {
	n.command = append(n.command, in)
	busy := c.Cycles < n.busyUntil
	at := len(n.command)
	switch {
	case n.command[0] == 0x05 && at > 1:
		if busy {
			return 1
		}
		return 0
	case n.command[0] == 0x03 && at > 4 && !busy:
		return c.Flash[(n.address()+uint32(at-5))%uint32(len(c.Flash))]
	}
	return 0xff
}

func (n *norFlash) selectChip(c *Chip, on bool) {
	if on == n.selected {
		return
	}
	n.selected = on
	if on {
		n.command = n.command[:0]
		return
	}
	if len(n.command) == 0 || c.Cycles < n.busyUntil {
		return
	}
	switch n.command[0] {
	case 0x06:
		n.enabled = true
		return
	case 0x02:
		if n.enabled && len(n.command) > 4 {
			c.programFlashRange(n.address(), n.command[4:])
			n.busyUntil = c.Cycles + norProgramCycles
			n.Programs++
		}
		n.enabled = false
	case 0x20:
		if n.enabled && len(n.command) == 4 {
			c.eraseFlashRange(n.address()&^0xfff, 4096)
			n.busyUntil = c.Cycles + norEraseCycles
			n.Erases++
		}
		n.enabled = false
	}
}

// Nor counts what the flash chip has done.
func (c *Chip) Nor() (programs, erases uint64) { return c.qmi.nor.Programs, c.qmi.nor.Erases }

// WatchdogLoads counts how often the program has fed the watchdog.
func (c *Chip) WatchdogLoads() uint64 { return c.wd.loads }

// MarkPowerOn makes the chip remember that it had no power, as the real one does until RUN is low.
func (c *Chip) MarkPowerOn() { c.powman.block.regs[powmanChipReset/4] |= 1 << 16 }

// Forget clears what only a loss of power clears.
func (c *Chip) Forget() { c.wd.scratch = [8]uint32{} }

// Rewound keeps the flash chip in step with a clock that begins anew.
func (c *Chip) Rewound() { c.qmi.nor.busyUntil, c.qmi.nor.selected = 0, false }
