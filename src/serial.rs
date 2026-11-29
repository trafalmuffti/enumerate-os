//! Bare COM1 (0x3F8) 16550 UART driver.
//!
//! UEFI's own console normally goes to the display, not to QEMU's
//! `-serial` capture. Writing to COM1 directly is what makes the
//! enumeration visible in serial output.

use core::arch::asm;

const BASE: u16 = 0x3F8;
const DATA: u16 = BASE;
const IER: u16 = BASE + 1;
const FCR: u16 = BASE + 2;
const LCR: u16 = BASE + 3;
const MCR: u16 = BASE + 4;
const LSR: u16 = BASE + 5;
const DLL: u16 = BASE;
const DLM: u16 = BASE + 1;

unsafe fn outb(port: u16, val: u8) {
    asm!("out dx, al", in("dx") port, in("al") val, options(nomem, nostack, preserves_flags));
}

unsafe fn inb(port: u16) -> u8 {
    let val: u8;
    asm!("in al, dx", out("al") val, in("dx") port, options(nomem, nostack, preserves_flags));
    val
}

/// Initialise COM1: 115200 baud, 8N1, FIFO on.
pub fn init() {
    unsafe {
        outb(IER, 0x00); // interrupts off
        outb(LCR, 0x80); // DLAB on
        outb(DLL, 0x01); // divisor 1 = 115200
        outb(DLM, 0x00);
        outb(LCR, 0x03); // 8 bits, no parity, 1 stop, DLAB off
        outb(FCR, 0xC7); // FIFO on, clear, 14-byte threshold
        outb(MCR, 0x0B); // DTR + RTS + OUT2
    }
}

pub fn write_byte(b: u8) {
    unsafe {
        // Wait for transmit holding register empty.
        while inb(LSR) & 0x20 == 0 {}
        outb(DATA, b);
    }
}

pub fn write_str(s: &str) {
    for &b in s.as_bytes() {
        if b == b'\n' {
            write_byte(b'\r');
        }
        write_byte(b);
    }
}

/// Non-blocking serial read: `Some(byte)` if one is waiting.
pub fn read_byte() -> Option<u8> {
    unsafe {
        if inb(LSR) & 0x01 != 0 {
            Some(inb(DATA))
        } else {
            None
        }
    }
}
