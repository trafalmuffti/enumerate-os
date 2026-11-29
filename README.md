# enumerate-os

A tiny operating-system-shaped thing: a **UEFI shell written in Rust**,
built only on the [`uefi`](https://crates.io/crates/uefi) and
[`raw-cpuid`](https://crates.io/crates/raw-cpuid) crates, whose whole job
is to **enumerate the machine** — CPUID and UEFI firmware state — and
print it to the **serial port**, which is the shell's console.

There is no kernel and no exit from boot services. The UEFI application
*is* the OS: firmware is the driver layer, the shell is the program.

## What it enumerates

**CPUID** (via `raw-cpuid`, plus a raw leaf dump via `__cpuid_count`)

- vendor and brand string, family / model / stepping, processor type
- feature flags from leaves 1 and 7 (SSE/AVX/AVX-512, AES-NI, RDRAND/RDSEED, …)
- base / max / bus frequencies, hypervisor presence, SME/SEV info
- every raw leaf from `0` to max basic and `0x8000_0000` to max extended,
  as `eax/ebx/ecx/edx`

**UEFI** (via the `uefi` crate)

- system table: UEFI revision, firmware vendor and revision,
  runtime-services revision, firmware time
- configuration tables: every GUID + address, with the well-known ones
  named (ACPI 1.0/2.0 RSDP, SMBIOS / SMBIOS 3.0, MPS, SAL, HOB list, …)
- variables: every variable name + vendor GUID
- memory map: entry count, totals and a breakdown by memory type
- handles & protocols: handle count and every distinct protocol GUID
  with the number of handles exposing it

## The shell

On boot it runs the full enumeration automatically — so a headless QEMU
run captures everything on serial without interaction — then drops to a
prompt that accepts input from **either the keyboard or the serial port**:

```
enumerate> help
enumerate> cpuid          decoded CPUID
enumerate> cpuid raw      raw CPUID leaf dump
enumerate> uefi           all UEFI enumeration
enumerate> uefi vars      variables only   (also: config | memmap | protocols)
enumerate> names          human-readable driver/controller names from every
                          Component Name 2 protocol handle (alias: uefi names)
enumerate> all            everything
enumerate> exit           power off via UEFI runtime services
```

## Build & run

```sh
rustup target add x86_64-unknown-uefi
cargo build --release --target x86_64-unknown-uefi
./run-qemu.sh            # interactive, serial on stdio
./run-qemu.sh capture    # headless; serial output lands in serial.log
```

`run-qemu.sh` stages the binary as `EFI/BOOT/BOOTX64.EFI` on a FAT ESP
image, boots it under QEMU with OVMF (`qemu-system-x86_64` + the `ovmf`
package), and wires COM1 to stdio. The shell writes to COM1 directly
(a small 16550 driver in `src/serial.rs`) and reads shell input from
COM1 too (the UEFI keyboard also works). Output is serial-only by
design: with `-display none`, OVMF mirrors its console onto the same
serial line, so writing to both would print everything twice.

A verified capture from `./run-qemu.sh capture` (QEMU `-cpu max`,
256 MiB, OVMF from Ubuntu's `ovmf` package) is in
[`docs/sample-serial-output.txt`](docs/sample-serial-output.txt).
Highlights: vendor `AuthenticAMD`, brand `QEMU TCG CPU version 2.5+`,
AVX2/SHA/RDSEED present in leaf 7; UEFI 2.7, firmware vendor
"Ubuntu distribution of EDK II"; 11 configuration tables (ACPI 1.0 and
2.0 RSDPs, SMBIOS and SMBIOS 3.0, HOB list, DXE Services, …);
40 UEFI variables; a 127-entry memory map; 239 handles exposing
162 distinct protocols. In capture mode the shell is then driven over
serial — `all` re-runs the enumeration and `exit` powers the VM off
through UEFI runtime services.

## Layout

- `src/main.rs` — entry point, enumeration, and the shell loop
- `src/serial.rs` — bare COM1 16550 UART driver (init, write, poll-read)
