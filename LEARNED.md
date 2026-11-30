# What I learned building enumerate-os

Everything that came out of the chat session that created this
repository (2026-11-29), across all of its threads: the build itself,
the QEMU run and its serial output, the protocol explanations, and the
bootloader discussion that followed.

## 1. The shape of the thing

- A UEFI application *can* be the whole "operating system": no kernel,
  no `ExitBootServices`, just a shell living inside boot services,
  with the firmware as the driver layer.
- In Rust that takes surprisingly little: the `uefi` crate (0.28) for
  firmware access and the `raw-cpuid` crate (11) for CPUID, targeting
  `x86_64-unknown-uefi`. The result is a single `BOOTX64.EFI`.
- Size of the first working version: **463 lines of Rust**
  (395 in `src/main.rs`, 68 in `src/serial.rs`); 611 lines counting
  `Cargo.toml`, `run-qemu.sh`, and the README. After the `names`
  command (below): 553 lines of Rust (485 + 68).

## 2. Serial output under QEMU

- The UEFI console does **not** reach QEMU's `-serial` capture. To get
  serial output you write to the hardware yourself: a bare 16550 UART
  driver for COM1 (`0x3F8`, 115200 8N1, FIFO on) is ~68 lines.
- Output must be **serial-only by design**: with `-display none`, OVMF
  mirrors its own console onto the same serial line, so writing to
  both the UEFI console and COM1 prints every line twice.
- Serial *input* has a timing trap: bytes sent while OVMF is still
  booting are read and dropped by the firmware's own serial console.
  A scripted run must wait (~20 s here) before sending shell commands.
- With those two fixes, a headless run works end to end: the shell
  enumerates at boot, accepts `all` and `names` over serial, and
  `exit` powers the VM off cleanly through UEFI runtime services.

## 3. What CPUID said about the QEMU machine (`-cpu max`, 256 MiB)

- Vendor `AuthenticAMD`, brand `QEMU TCG CPU version 2.5+`,
  family 6, model 6, stepping 3, hypervisor identified as QEMU.
- Leaf 1 features include AVX, AES-NI, PCLMULQDQ, POPCNT, RDRAND,
  SSE4.1/4.2, FMA, F16C, XSAVE.
- Leaf 7 features include AVX2, BMI1/2, RDSEED, ADX, SMAP, SHA,
  FSGSBASE, CLFLUSHOPT.
- Max basic leaf `0xD`, max extended leaf `0x8000000A`; a raw dump of
  every leaf is as useful as the decoded view when you distrust the
  decoder.

## 4. What UEFI said about the QEMU/OVMF machine

- UEFI revision **2.7**; firmware vendor "Ubuntu distribution of
  EDK II", firmware revision `0x10000`; firmware clock readable via
  runtime services.
- **11 configuration tables**, including ACPI 1.0 RSDP
  (`0xfb7e000`) and ACPI 2.0 RSDP (`0xfb7e014`) — adjacent, both
  present — plus SMBIOS, SMBIOS 3.0, the HOB list, DXE Services,
  Memory Type Information, and Debug Image Info.
- **40 UEFI variables** enumerated by name + vendor GUID.
- **Memory map: 127 entries**, broken down by type (209 MiB
  conventional in a 256 MiB VM; the large "reserved" total is the PCI
  MMIO region above 4 GiB, not RAM).
- **239 handles exposing 162 distinct protocols** — a stock OVMF is
  already a small operating system before your code runs.

## 5. Ten protocols from that list, explained

A protocol is a struct of function pointers published on a handle
under a GUID; `ProtocolsPerHandle` is the whole registry.

1. **Loaded Image** (`5b1b31a1-…`, ×102) — one per loaded image:
   where it sits in memory, its size, where it was loaded from.
   ×102 = OVMF had loaded ~100 drivers before we ran.
2. **Device Path** (`09576e91-…`, ×35) — UEFI's address for hardware:
   a node chain like `PciRoot(0x0)/Pci(0x1F,0x2)/Sata(0x0)`, used
   instead of drive letters or `/dev` nodes.
3. **Simple Text Input** (`387477c1-…`, ×3) — the keyboard,
   abstracted: read a keystroke, wait on a key event. Multiple
   instances because input can arrive via console, serial, etc.
4. **Simple Text Output** (`387477c2-…`, ×4) — the matching text
   screen: write UTF-16, move cursor, clear. Deliberately primitive.
5. **Serial I/O** (`bb25cf6f-…`, ×1) — UEFI's own UART abstraction
   (baud/parity/read/write). We bypassed it and programmed the 16550
   directly — the more OS-like route, and it works even with no
   Serial I/O driver present.
6. **Block I/O** (`964e5b21-…`, ×3) — raw sectors by LBA, plus media
   geometry. No filenames.
7. **Disk I/O** (`ce345171-…`, ×3) — layered on Block I/O; turns byte
   offsets into block operations and handles unaligned access.
   Filesystems consume this, not Block I/O. (The low protocol +
   convenience protocol pairing is a pattern all over UEFI.)
8. **Simple File System** (`964e5b22-…`, ×1) — `OpenVolume` gives a
   root directory; from there, files by name. The single instance is
   the FAT ESP `BOOTX64.EFI` was loaded from — and the entire reason
   a bootloader can find a kernel by filename.
9. **Simple Network** (`a19832b9-…`, ×3) — the NIC at frame level:
   raw Ethernet transmit/receive and the MAC address. IP, DHCP, and
   PXE are separate protocols stacked on top.
10. **Component Name 2** (`6a7a5cff-…`, ×65) — self-description: a
    driver reports human-readable names for itself and its
    controllers, per language. Purely cosmetic, and most drivers
    implement it anyway.

## 6. The `names` command (Component Name 2 in practice)

- Added later in the same chat: locate every Component Name 2
  handle, open each read-only (`GetProtocol`, exclusive open as
  fallback), prefer English from its supported-languages list, and
  print the driver name — plus the controller name when the driver
  manages that handle and reports a different one.
- Result: **65/65 handles named, 54 distinct driver names** —
  PCI Bus, the Virtio family (PCI, Block, SCSI, RNG, Serial, FS,
  Net, GPU), FAT and UDF filesystem drivers, the full network stack
  (MNP, ARP, DHCP/DHCP6, IP4/IP6, UDP/UDP6, TCP, MTFTP, DNS, HTTP,
  PXE, iSCSI), USB UHCI/EHCI/XHCI, QEMU Video, and more. Duplicates
  are real instances (Console Splitter ×5, TCP ×2, HttpDxe ×2).
- Exactly one handle reported a distinct controller name: driver
  "iPXE 82574l", controller "iPXE 82574l (0000:00:02.0,
  52:54:00:12:34:56)" — the e1000 NIC, with PCI address and MAC.

## 7. The second-stage bootloader — the line this project doesn't cross

- enumerate-os is a guest of the firmware. A real OS cannot be: its
  **second-stage bootloader has to interact with UEFI and initialize
  things**, then hand over a machine the kernel owns.
- Its jobs, in order: load the kernel (Simple File System + Loaded
  Image / device paths); collect the machine description while
  firmware still owns it (memory map, GOP framebuffer, and the
  config tables — the ACPI RSDP above all); call
  **ExitBootServices**, the point of no return, passing the
  memory-map key to prove your copy of the map is current; then
  initialize what is now yours (own page tables, GDT/IDT, interrupt
  controllers, timers) and pass the kernel a boot-info struct with
  everything salvaged.
- After ExitBootServices the protocols and console are gone; only
  runtime services survive (variables, time, reset) — which is why
  enumerate-os's `exit` works from inside a UEFI app, while a real
  kernel needs its own shutdown path.
- Seen this way, a second stage is basically this project's
  `uefi memmap` + `uefi config` + one file load, done once, in
  anger, with ExitBootServices at the end.

## 8. What Linux's second stage is

- Linux has no single one; two things share the job.
- **The bootloader proper is usually GRUB 2.** In the BIOS story it
  is literally staged: stage 1 (446 bytes in the MBR), stage 1.5
  (`core.img` in the post-MBR gap, just enough filesystem to
  continue), stage 2 in `/boot/grub` (menu; loads kernel +
  initramfs). On UEFI, GRUB is a `.efi` application playing the
  same role.
- **The kernel image carries its own second stage.** A `bzImage` is
  boot sector + real-mode setup + a decompressor wrapped around the
  compressed kernel. The decompressor relocates itself, extracts
  `vmlinux`, builds the early page tables, and jumps to
  `startup_64`. GRUB does none of that; it only places the blob.
- **On UEFI, the kernel also has an EFI stub** (`CONFIG_EFI_STUB`,
  since 2012): the `bzImage` is itself a valid PE/COFF UEFI
  executable, so firmware — or a minimal boot manager like
  systemd-boot — can load it with no GRUB at all. The stub does the
  true second-stage work in that path: memory map and framebuffer,
  ExitBootServices, then the same decompressor.
- Mapping it back: GRUB/systemd-boot is the loader, but the EFI stub
  + decompressor is the piece you would actually be writing for a
  real OS of your own.
