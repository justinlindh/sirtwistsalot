/* Where everything goes. Derived from the script of cortex-m-rt, with one difference: all code and constants run
   from RAM. So the flash can be written while the program goes on, and nothing ever waits for it.

   Flash, 4 MB:
     0x10000000  the program, which `boot` in start.rs copies to RAM before anything else runs
     0x10100000  two sectors with the motors' square, which no flashing of the program touches */

MEMORY
{
  FLASH : ORIGIN = 0x10000000, LENGTH = 1024K
  /* At the start of RAM, so that a stack that grows too long runs into nothing and stops the program, instead of
     overwriting anything. */
  STACK : ORIGIN = 0x20000000, LENGTH = 32K
  RAM : ORIGIN = 0x20008000, LENGTH = 480K
}

_stack_start = ORIGIN(STACK) + LENGTH(STACK);
_stack_end = ORIGIN(STACK);

EXTERN(Reset);
EXTERN(boot);
ENTRY(boot);
EXTERN(__EXCEPTIONS);
EXTERN(__INTERRUPTS);
EXTERN(DefaultHandler);
EXTERN(HardFaultTrampoline);
/* The names of all interrupts, from the chip's own crate. */
INCLUDE device.x
PROVIDE(NonMaskableInt = DefaultHandler);
PROVIDE(MemoryManagement = DefaultHandler);
PROVIDE(BusFault = DefaultHandler);
PROVIDE(UsageFault = DefaultHandler);
PROVIDE(SecureFault = DefaultHandler);
PROVIDE(SVCall = DefaultHandler);
PROVIDE(DebugMonitor = DefaultHandler);
PROVIDE(PendSV = DefaultHandler);
PROVIDE(SysTick = DefaultHandler);
PROVIDE(DefaultHandler = DefaultHandler_);
PROVIDE(HardFault = HardFault_);
PROVIDE(__pre_init = DefaultPreInit);

SECTIONS
{
  .vector_table ORIGIN(FLASH) :
  {
    __vector_table = .;
    LONG(_stack_start);
    LONG(boot);
    __exceptions = .;
    KEEP(*(.vector_table.exceptions));
    KEEP(*(.vector_table.interrupts));
    . = ALIGN(4);
    __evector_table = .;
  } > FLASH

  /* What the chip's own boot program looks for within the first 4 KB. */
  .start_block : ALIGN(4)
  {
    __start_block_addr = .;
    KEEP(*(.start_block));
    . = ALIGN(4);
  } > FLASH

  /* The only code that runs from flash. */
  .boot : ALIGN(4)
  {
    KEEP(*(.boot));
    . = ALIGN(4);
  } > FLASH

  .data : ALIGN(512)
  {
    __sprogram = .;
    *(.Reset);
    *(.text .text.*);
    *(.HardFaultTrampoline);
    *(.HardFault.*);
    . = ALIGN(4);
    __ecode = .;
    *(.rodata .rodata.*);
    . = ALIGN(4);
    *(.data .data.*);
    . = ALIGN(4);
    __eprogram = .;
  } > RAM AT > FLASH
  __lprogram = LOADADDR(.data);
  /* Nothing is left for the start code of cortex-m-rt to copy. */
  __sdata = __eprogram;
  __edata = __eprogram;
  __sidata = __lprogram;

  .bss (NOLOAD) : ALIGN(4)
  {
    __sbss = .;
    *(.bss .bss.*);
    *(COMMON);
    . = ALIGN(4);
    __ebss = .;
  } > RAM

  /* Neither cleared nor filled, so it also survives a reset. */
  .uninit (NOLOAD) : ALIGN(4)
  {
    *(.uninit .uninit.*);
    . = ALIGN(4);
    __euninit = .;
  } > RAM

  .got (NOLOAD) : { KEEP(*(.got .got.*)); }
  /DISCARD/ : { *(.ARM.exidx .ARM.exidx.*); *(.ARM.extab.*); }
}

ASSERT(__start_block_addr < ORIGIN(FLASH) + 4K, "The image block is too far from the start for the boot program");
/* deploy/files/pico.cfg writes the first 512 bytes last, page by page, and counts on this. */
ASSERT(__start_block_addr >= ORIGIN(FLASH) + 256, "The image block belongs into the last page to be written");
ASSERT(__lprogram >= ORIGIN(FLASH) + 512, "The program begins within the part that is written last");
ASSERT(__lprogram % 4 == 0 && __sprogram % 4 == 0 && __eprogram % 4 == 0, ".data must consist of whole words");
ASSERT(__sprogram >= _stack_start, "The program would lie in the stack");
ASSERT(SIZEOF(.got) == 0, "There is relocatable code");
ASSERT(ORIGIN(FLASH) + LENGTH(FLASH) <= 0x10100000, "The program would reach the motors' square");
