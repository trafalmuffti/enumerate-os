#![no_main]
#![no_std]

extern crate alloc;

mod serial;

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::arch::x86_64::__cpuid_count;
use raw_cpuid::CpuId;
use uefi::prelude::*;
use uefi::proto::console::text::Key;
use uefi::proto::driver::ComponentName2;
use uefi::Identify;
use uefi::table::boot::{OpenProtocolAttributes, OpenProtocolParams};
use uefi::table::boot::SearchType;
use uefi::table::runtime::ResetType;

/// One line out to the serial port, which is this shell's console.
///
/// The UEFI console is deliberately *not* used for output: under QEMU
/// with `-display none`, OVMF mirrors the console onto the same serial
/// line, so writing to both would print every line twice in the
/// serial capture.
fn emit(line: &str) {
    serial::write_str(line);
    serial::write_str("\n");
}

macro_rules! out {
    ($($arg:tt)*) => { emit(&format!($($arg)*)) };
}

// ---------------------------------------------------------------- CPUID

fn cpuid_decoded() {
    let cpuid = CpuId::new();
    out!("== CPUID (decoded, via raw-cpuid) ==");
    if let Some(v) = cpuid.get_vendor_info() {
        out!("vendor: {}", v.as_str());
    }
    if let Some(b) = cpuid.get_processor_brand_string() {
        out!("brand:  {}", b.as_str());
    }
    if let Some(f) = cpuid.get_feature_info() {
        out!(
            "family: {} (base {} + ext {})  model: {} (base {} + ext {})  stepping: {}",
            f.family_id(),
            f.base_family_id(),
            f.extended_family_id(),
            f.model_id(),
            f.base_model_id(),
            f.extended_model_id(),
            f.stepping_id()
        );
        out!("brand index: {}  max logical CPUs/package: {}  CLFLUSH line: {} bytes", f.brand_index(), f.max_logical_processor_ids(), f.cflush_cache_line_size() * 8);
        let mut feats: Vec<&str> = Vec::new();
        if f.has_fpu() { feats.push("fpu"); }
        if f.has_vme() { feats.push("vme"); }
        if f.has_pse() { feats.push("pse"); }
        if f.has_tsc() { feats.push("tsc"); }
        if f.has_msr() { feats.push("msr"); }
        if f.has_pae() { feats.push("pae"); }
        if f.has_cmpxchg8b() { feats.push("cx8"); }
        if f.has_apic() { feats.push("apic"); }
        if f.has_cmpxchg16b() { feats.push("cx16"); }
        if f.has_mmx() { feats.push("mmx"); }
        if f.has_fxsave_fxstor() { feats.push("fxsr"); }
        if f.has_sse() { feats.push("sse"); }
        if f.has_sse2() { feats.push("sse2"); }
        if f.has_sse3() { feats.push("sse3"); }
        if f.has_pclmulqdq() { feats.push("pclmulqdq"); }
        if f.has_ssse3() { feats.push("ssse3"); }
        if f.has_fma() { feats.push("fma"); }
        if f.has_sse41() { feats.push("sse4.1"); }
        if f.has_sse42() { feats.push("sse4.2"); }
        if f.has_x2apic() { feats.push("x2apic"); }
        if f.has_movbe() { feats.push("movbe"); }
        if f.has_popcnt() { feats.push("popcnt"); }
        if f.has_tsc_deadline() { feats.push("tsc-deadline"); }
        if f.has_aesni() { feats.push("aesni"); }
        if f.has_xsave() { feats.push("xsave"); }
        if f.has_avx() { feats.push("avx"); }
        if f.has_f16c() { feats.push("f16c"); }
        if f.has_rdrand() { feats.push("rdrand"); }
        if f.has_hypervisor() { feats.push("hypervisor"); }
        out!("features (leaf 1): {}", feats.join(" "));
    }
    if let Some(e) = cpuid.get_extended_feature_info() {
        let mut feats: Vec<&str> = Vec::new();
        if e.has_fsgsbase() { feats.push("fsgsbase"); }
        if e.has_bmi1() { feats.push("bmi1"); }
        if e.has_hle() { feats.push("hle"); }
        if e.has_avx2() { feats.push("avx2"); }
        if e.has_bmi2() { feats.push("bmi2"); }
        if e.has_rdseed() { feats.push("rdseed"); }
        if e.has_adx() { feats.push("adx"); }
        if e.has_smap() { feats.push("smap"); }
        if e.has_avx512f() { feats.push("avx512f"); }
        if e.has_sha() { feats.push("sha"); }
        if e.has_clflushopt() { feats.push("clflushopt"); }
        out!("features (leaf 7): {}", feats.join(" "));
    }
    if let Some(freq) = cpuid.get_processor_frequency_info() {
        out!(
            "frequency: base {} MHz, max {} MHz, bus {} MHz",
            freq.processor_base_frequency(),
            freq.processor_max_frequency(),
            freq.bus_frequency()
        );
    }
    if let Some(hv) = cpuid.get_hypervisor_info() {
        out!("hypervisor: {:?}", hv.identify());
    }
    if let Some(enc) = cpuid.get_memory_encryption_info() {
        out!(
            "memory encryption: SME {} SEV {} (max encrypted ASID {})",
            enc.has_sme(),
            enc.has_sev(),
            enc.max_encrypted_guests()
        );
    }
}

fn cpuid_raw() {
    out!("== CPUID (raw leaves, via __cpuid_count) ==");
    let max_basic = __cpuid_count(0, 0).eax;
    let max_ext = __cpuid_count(0x8000_0000, 0).eax;
    out!("max basic leaf: {max_basic:#x}  max extended leaf: {max_ext:#x}");
    for leaf in 0..=max_basic {
        // Leaf 0xD and 0x4 have meaningful sub-leaves; dump 0..=3 for them.
        let subs: u32 = if leaf == 0xD || leaf == 4 { 4 } else { 1 };
        for sub in 0..subs {
            let r = __cpuid_count(leaf, sub);
            out!(
                "cpuid {leaf:08x}:{sub}: eax={:08x} ebx={:08x} ecx={:08x} edx={:08x}",
                r.eax, r.ebx, r.ecx, r.edx
            );
            if leaf == 0xD && r.eax == 0 && sub > 1 { break; }
        }
    }
    if max_ext >= 0x8000_0000 {
        for leaf in 0x8000_0000..=max_ext {
            let r = __cpuid_count(leaf, 0);
            out!(
                "cpuid {leaf:08x}:0: eax={:08x} ebx={:08x} ecx={:08x} edx={:08x}",
                r.eax, r.ebx, r.ecx, r.edx
            );
        }
    }
}

// ----------------------------------------------------------------- UEFI

fn known_config_name(guid: &uefi::Guid) -> Option<&'static str> {
    use uefi::table::cfg::*;
    let g = *guid;
    if g == ACPI2_GUID { Some("ACPI 2.0 (RSDP)") }
    else if g == ACPI_GUID { Some("ACPI 1.0 (RSDP)") }
    else if g == SMBIOS_GUID { Some("SMBIOS") }
    else if g == SMBIOS3_GUID { Some("SMBIOS 3.0") }
    else if g == DEBUG_IMAGE_INFO_GUID { Some("Debug Image Info") }
    else if g == DXE_SERVICES_GUID { Some("DXE Services") }
    else if g == HAND_OFF_BLOCK_LIST_GUID { Some("HOB List") }
    else if g == MEMORY_TYPE_INFORMATION_GUID { Some("Memory Type Information") }
    else if g == ESRT_GUID { Some("ESRT (firmware resources)") }
    else if g == PROPERTIES_TABLE_GUID { Some("UEFI Properties Table") }
    else { None }
}

fn uefi_summary(st: &SystemTable<Boot>) {
    out!("== UEFI (system table) ==");
    out!("UEFI revision:      {}", st.uefi_revision());
    out!("firmware vendor:    {}", st.firmware_vendor());
    out!("firmware revision:  {:#x}", st.firmware_revision());
    let rt = st.runtime_services();
    match rt.get_time() {
        Ok(t) => out!("firmware time:      {t}"),
        Err(e) => out!("firmware time:      <unavailable: {e:?}>"),
    }
}

fn uefi_config(st: &SystemTable<Boot>) {
    out!("== UEFI configuration tables ({}) ==", st.config_table().len());
    for entry in st.config_table() {
        match known_config_name(&entry.guid) {
            Some(name) => out!("{} @ {:p}  ({name})", entry.guid, entry.address),
            None => out!("{} @ {:p}", entry.guid, entry.address),
        }
    }
}

fn uefi_vars(st: &SystemTable<Boot>) {
    let rt = st.runtime_services();
    out!("== UEFI variables ==");
    match rt.variable_keys() {
        Ok(keys) => {
            out!("count: {}", keys.len());
            for k in &keys {
                out!("{k}");
            }
        }
        Err(e) => out!("<variable enumeration failed: {e:?}>"),
    }
}

fn uefi_memmap(st: &SystemTable<Boot>) {
    out!("== UEFI memory map ==");
    let bs = st.boot_services();
    let size = bs.memory_map_size();
    let mut buf = alloc::vec![0u8; size.map_size + 8 * size.entry_size];
    match bs.memory_map(&mut buf) {
        Ok(map) => {
            let mut by_type: BTreeMap<String, (u64, u64)> = BTreeMap::new();
            let mut total_pages: u64 = 0;
            for e in map.entries() {
                let (cnt, pages) = by_type.entry(format!("{:?}", e.ty)).or_insert((0, 0));
                *cnt += 1;
                *pages += e.page_count;
                total_pages += e.page_count;
            }
            out!("entries: {}  total: {} MiB", map.entries().count(), total_pages * 4 / 1024);
            for (ty, (cnt, pages)) in &by_type {
                out!("{ty}: {cnt} entries, {} MiB", pages * 4 / 1024);
            }
            out!("-- first entries --");
            for e in map.entries().take(12) {
                out!(
                    "{:?} phys={:#x} pages={} ({:#x} bytes) attr={:?}",
                    e.ty, e.phys_start, e.page_count, e.page_count * 4096, e.att
                );
            }
        }
        Err(e) => out!("<memory map failed: {e:?}>"),
    }
}

fn uefi_protocols(st: &SystemTable<Boot>) {
    out!("== UEFI handles & protocols ==");
    let bs = st.boot_services();
    match bs.locate_handle_buffer(SearchType::AllHandles) {
        Ok(handles) => {
            out!("handles: {}", handles.len());
            let mut counts: BTreeMap<String, u64> = BTreeMap::new();
            for &h in handles.iter() {
                if let Ok(protos) = bs.protocols_per_handle(h) {
                    for g in protos.iter() {
                        *counts.entry(format!("{g}")).or_insert(0) += 1;
                    }
                }
            }
            out!("distinct protocols: {}", counts.len());
            for (g, c) in &counts {
                out!("{g}  x{c}");
            }
        }
        Err(e) => out!("<handle enumeration failed: {e:?}>"),
    }
}

fn uefi_names(st: &SystemTable<Boot>) {
    out!("== Component Name 2: human-readable names ==");
    let bs = st.boot_services();
    let handles = match bs.locate_handle_buffer(SearchType::ByProtocol(&ComponentName2::GUID)) {
        Ok(h) => h,
        Err(e) => {
            out!("<locate ComponentName2 handles failed: {e:?}>");
            return;
        }
    };
    out!("Component Name 2 handles: {}", handles.len());
    let mut distinct: Vec<String> = Vec::new();
    let mut named = 0usize;
    for (i, &handle) in handles.iter().enumerate() {
        // Read-only open (GetProtocol) so we never disturb the driver;
        // fall back to an exclusive open if firmware refuses it.
        let opened = unsafe {
            bs.open_protocol::<ComponentName2>(
                OpenProtocolParams {
                    handle,
                    agent: bs.image_handle(),
                    controller: None,
                },
                OpenProtocolAttributes::GetProtocol,
            )
        };
        let cn = match opened {
            Ok(cn) => cn,
            Err(_) => match bs.open_protocol_exclusive::<ComponentName2>(handle) {
                Ok(cn) => cn,
                Err(e) => {
                    out!("[{}] handle {:p}: <open failed: {:?}>", i, handle.as_ptr(), e.status());
                    continue;
                }
            },
        };
        // Pick English if offered, otherwise the driver's first language.
        let langs: Vec<String> = match cn.supported_languages() {
            Ok(iter) => iter.map(|l| l.to_string()).collect(),
            Err(_) => alloc::vec!["en".to_string()],
        };
        let lang = langs
            .iter()
            .find(|l| l.as_str() == "en" || l.starts_with("en-") || l.starts_with("en;"))
            .cloned()
            .unwrap_or_else(|| langs.first().cloned().unwrap_or_else(|| "en".to_string()));
        // Driver name: try the chosen language, then every other offered one.
        let mut driver: Option<String> = None;
        for l in core::iter::once(&lang).chain(langs.iter().filter(|l| *l != &lang)) {
            if let Ok(name) = cn.driver_name(l) {
                driver = Some(format!("{name}"));
                break;
            }
        }
        // Controller name for this handle itself, if the driver manages it.
        let mut controller: Option<String> = None;
        for l in core::iter::once(&lang).chain(langs.iter().filter(|l| *l != &lang)) {
            if let Ok(name) = cn.controller_name(handle, None, l) {
                controller = Some(format!("{name}"));
                break;
            }
        }
        match &driver {
            Some(d) => {
                named += 1;
                if !distinct.contains(d) {
                    distinct.push(d.clone());
                }
            }
            None => {}
        }
        match (driver, controller) {
            (Some(d), Some(c)) if c != d => {
                out!("[{i}] {:p}: driver \"{d}\"  controller \"{c}\"", handle.as_ptr())
            }
            (Some(d), _) => out!("[{i}] {:p}: \"{d}\"", handle.as_ptr()),
            (None, Some(c)) => out!("[{i}] {:p}: controller \"{c}\"", handle.as_ptr()),
            (None, None) => {
                out!("[{i}] {:p}: <no name in any language: {}>", handle.as_ptr(), langs.join(";"))
            }
        }
    }
    out!("named: {named}/{}  distinct driver names: {}", handles.len(), distinct.len());
}

fn uefi_all(st: &SystemTable<Boot>) {
    uefi_summary(st);
    uefi_config(st);
    uefi_vars(st);
    uefi_memmap(st);
    uefi_protocols(st);
}

// ---------------------------------------------------------------- shell

fn help() {
    out!("commands:");
    out!("  help            this list");
    out!("  cpuid           decoded CPUID (vendor, brand, family/model, features)");
    out!("  cpuid raw       raw CPUID leaf dump");
    out!("  uefi            UEFI summary + config tables + variables + memory map + protocols");
    out!("  uefi vars       UEFI variables only");
    out!("  uefi config     configuration tables only");
    out!("  uefi memmap     memory map summary only");
    out!("  uefi protocols  handles & protocols only");
    out!("  names, uefi names  human-readable names from Component Name 2 handles");
    out!("  all             cpuid (decoded + raw) and uefi, everything");
    out!("  clear           clear the console");
    out!("  exit, shutdown  power off via UEFI runtime services");
    out!("  reboot          reset via UEFI runtime services");
}

fn run(cmd: &str, st: &mut SystemTable<Boot>) {
    match cmd {
        "" => {}
        "help" => help(),
        "cpuid" => cpuid_decoded(),
        "cpuid raw" => cpuid_raw(),
        "uefi" => uefi_all(st),
        "uefi vars" => uefi_vars(st),
        "uefi config" => uefi_config(st),
        "uefi memmap" => uefi_memmap(st),
        "uefi protocols" => uefi_protocols(st),
        "names" | "uefi names" => uefi_names(st),
        "all" => {
            cpuid_decoded();
            cpuid_raw();
            uefi_all(st);
        }
        "clear" => {
            let _ = st.stdout().clear();
            serial::write_str("\x1b[2J\x1b[H");
        }
        "exit" | "shutdown" => {
            out!("shutting down via UEFI runtime services...");
            st.runtime_services()
                .reset(ResetType::SHUTDOWN, Status::SUCCESS, None);
        }
        "reboot" => {
            out!("resetting via UEFI runtime services...");
            st.runtime_services()
                .reset(ResetType::COLD, Status::SUCCESS, None);
        }
        other => out!("unknown command: {other} (try `help`)"),
    }
}

#[entry]
fn main(_image: Handle, mut st: SystemTable<Boot>) -> Status {
    serial::init();
    uefi::helpers::init(&mut st).expect("UEFI helpers init failed");

    out!("");
    out!("enumerate-os — a UEFI shell that enumerates the machine");
    out!("========================================================");
    // The point of the exercise: enumerate everything, to serial, at boot,
    // so a headless QEMU run captures it without any interaction.
    cpuid_decoded();
    cpuid_raw();
    uefi_all(&st);
    out!("");
    help();
    out!("");
    out!("Type on either the keyboard or the serial port. `exit` powers off.");

    // Shell loop: line input from serial (byte-wise) or the UEFI keyboard.
    let mut line = String::new();
    loop {
        serial::write_str("\r\nenumerate> ");
        line.clear();
        'line: loop {
            // Serial first: it is what an automated QEMU run drives.
            if let Some(b) = serial::read_byte() {
                match b {
                    b'\r' | b'\n' => {
                        serial::write_str("\r\n");
                        break 'line;
                    }
                    0x08 | 0x7f => {
                        if line.pop().is_some() {
                            serial::write_str("\x08 \x08");
                        }
                    }
                    0x20..=0x7e => {
                        line.push(b as char);
                        serial::write_byte(b);
                    }
                    _ => {}
                }
                continue;
            }
            // Keyboard, non-blocking.
            if let Ok(Some(key)) = st.stdin().read_key() {
                match key {
                    Key::Printable(c) => {
                        let ch = char::from(c);
                        match ch {
                            '\r' | '\n' => break 'line,
                            '\x08' => {
                                line.pop();
                            }
                            _ => {
                                line.push(ch);
                                serial::write_byte(ch as u8);
                            }
                        }
                    }
                    Key::Special(uefi::proto::console::text::ScanCode::ESCAPE) => {
                        line.clear();
                        break 'line;
                    }
                    _ => {}
                }
                continue;
            }
            // Nothing yet: yield a little so we don't spin at 100%.
            st.boot_services().stall(10_000);
        }
        let cmd = line.trim().to_lowercase();
        run(&cmd, &mut st);
    }
}
