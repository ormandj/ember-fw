/* ATtiny1616 (avrxmega3) linker script for rust-lld (zero avr-gcc dependency) */
/* 16 KiB Flash at 0x0000 (mapped into data space at 0x8000..0xBFFF) */
/*  2 KiB SRAM  at 0x3800..0x3FFF (VMA 0x00803800) */

ENTRY(_start)

MEMORY
{
    FLASH        (rx)   : ORIGIN = 0x00000000, LENGTH = 16K
    MAPPED_FLASH (r)    : ORIGIN = 0x00808000, LENGTH = 16K
    RAM          (rw!x) : ORIGIN = 0x00803800, LENGTH = 2K
}

__stack_top = 0x3FFF;

SECTIONS
{
    .text 0x00000000 :
    {
        KEEP(*(.vectors))
        *(.text .text.*)
        . = ALIGN(2);
    } > FLASH

    /* ATtiny1616 maps 16 KiB flash into data address space starting at 0x8000.
       Placing .rodata VMA at 0x00808000 + LMA lets LD read const data directly from flash. */
    __rodata_lma = LOADADDR(.text) + SIZEOF(.text);
    .rodata (0x00808000 + __rodata_lma) : AT(__rodata_lma)
    {
        KEEP(*(.rodata.EMBER_BUILD_PROFILE))
        *(.rodata .rodata.*)
        . = ALIGN(2);
    } > MAPPED_FLASH

    __data_lma = LOADADDR(.rodata) + SIZEOF(.rodata);
    .data 0x00803800 : AT(__data_lma)
    {
        __sdata = .;
        *(.data .data.*)
        . = ALIGN(2);
        __edata = .;
    } > RAM

    .bss (NOLOAD) :
    {
        __sbss = .;
        *(.bss .bss.*)
        *(COMMON)
        . = ALIGN(2);
        __ebss = .;
    } > RAM

    __sdata_load = LOADADDR(.data);
    __flash_end = LOADADDR(.data) + SIZEOF(.data);
    ASSERT(__flash_end <= 16K, "FLASH overflow: firmware exceeds 16 KiB ATtiny1616 limit")
    /* Reserve at least 512 bytes (0x3E00..=0x3FFF) for call stack and ISR frames. */
    ASSERT(__ebss <= 0x00803E00, "SRAM overflow: less than 512 bytes reserved for stack")
    ASSERT((SIZEOF(.data) + SIZEOF(.bss)) <= 1536, "SRAM data+bss exceeds 1536 B limit")

    /DISCARD/ :
    {
        *(.comment*)
        *(.note*)
    }
}
