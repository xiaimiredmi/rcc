// Mach-O 64-bit executable writer (x86-64 / arm64).
// Layout: __PAGEZERO + __TEXT(__text) + __DATA(__data/__bss) + LC_UNIXTHREAD.
// Contains no dyld info; it is a "static Mach-O" that the kernel jumps into directly using the thread state.

use crate::assembler::{FixKind, SEC_DATA, SEC_RODATA, SEC_TEXT};
use crate::link::Merged;

fn align_up(v: u64, a: u64) -> u64 {
    if a == 0 {
        return v;
    }
    (v + a - 1) / a * a
}

const PAGE: u64 = 0x1000;
const TEXT_VMADDR: u64 = 0x1_0000_0000;

const LC_SEGMENT_64: u32 = 0x19;
const LC_UNIXTHREAD: u32 = 0x5;
const MH_EXECUTE: u32 = 2;
const MH_MAGIC_64: u32 = 0xFEED_FACF;

const CPU_TYPE_X86_64: u32 = 0x0100_0007;
const CPU_TYPE_ARM64: u32 = 0x0100_000C;
const CPU_SUBTYPE_X86_64_ALL: u32 = 3;
const CPU_SUBTYPE_ARM64_ALL: u32 = 0;

const X86_THREAD_STATE64: u32 = 4;
const ARM_THREAD_STATE64: u32 = 6;

fn seg(name: &str, vmaddr: u64, vmsize: u64, fileoff: u64, filesize: u64, maxprot: u32, initprot: u32, nsects: u32) -> Vec<u8> {
    let mut b = Vec::with_capacity(72);
    b.extend_from_slice(&LC_SEGMENT_64.to_le_bytes());
    b.extend_from_slice(&(72u32 + nsects * 80).to_le_bytes());
    let mut n = [0u8; 16];
    for (i, c) in name.as_bytes().iter().take(16).enumerate() {
        n[i] = *c;
    }
    b.extend_from_slice(&n);
    b.extend_from_slice(&vmaddr.to_le_bytes());
    b.extend_from_slice(&vmsize.to_le_bytes());
    b.extend_from_slice(&fileoff.to_le_bytes());
    b.extend_from_slice(&filesize.to_le_bytes());
    b.extend_from_slice(&maxprot.to_le_bytes());
    b.extend_from_slice(&initprot.to_le_bytes());
    b.extend_from_slice(&nsects.to_le_bytes());
    b.extend_from_slice(&0u32.to_le_bytes());
    b
}

fn sect(sectname: &str, segname: &str, addr: u64, size: u64, offset: u32, align: u32, flags: u32) -> Vec<u8> {
    let mut b = Vec::with_capacity(80);
    let mut n1 = [0u8; 16];
    for (i, c) in sectname.as_bytes().iter().take(16).enumerate() {
        n1[i] = *c;
    }
    let mut n2 = [0u8; 16];
    for (i, c) in segname.as_bytes().iter().take(16).enumerate() {
        n2[i] = *c;
    }
    b.extend_from_slice(&n1);
    b.extend_from_slice(&n2);
    b.extend_from_slice(&addr.to_le_bytes());
    b.extend_from_slice(&size.to_le_bytes());
    b.extend_from_slice(&offset.to_le_bytes());
    b.extend_from_slice(&align.to_le_bytes());
    b.extend_from_slice(&0u32.to_le_bytes()); // reloff
    b.extend_from_slice(&0u32.to_le_bytes()); // nreloc
    b.extend_from_slice(&flags.to_le_bytes());
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(&0u32.to_le_bytes());
    b
}

/// x86-64 thread state: 21 64-bit words, rip is the 17th.
fn unixthread_x86_64(rip: u64) -> Vec<u8> {
    let mut st = Vec::with_capacity(21 * 8);
    for _ in 0..16 {
        st.extend_from_slice(&0u64.to_le_bytes());
    }
    st.extend_from_slice(&rip.to_le_bytes()); // rip
    st.extend_from_slice(&0x200u64.to_le_bytes()); // rflags: IF=1
    for _ in 0..3 {
        st.extend_from_slice(&0u64.to_le_bytes());
    }
    let mut b = Vec::new();
    b.extend_from_slice(&LC_UNIXTHREAD.to_le_bytes());
    b.extend_from_slice(&(16u32 + st.len() as u32).to_le_bytes());
    b.extend_from_slice(&X86_THREAD_STATE64.to_le_bytes());
    b.extend_from_slice(&(st.len() as u32 / 4).to_le_bytes());
    b.extend_from_slice(&st);
    b
}

/// arm64 thread state: x[29], fp, lr, sp, pc, cpsr, pad
fn unixthread_arm64(pc: u64) -> Vec<u8> {
    let mut st = Vec::with_capacity(272);
    for _ in 0..29 {
        st.extend_from_slice(&0u64.to_le_bytes());
    }
    st.extend_from_slice(&0u64.to_le_bytes()); // fp
    st.extend_from_slice(&0u64.to_le_bytes()); // lr
    st.extend_from_slice(&0u64.to_le_bytes()); // sp (filled in by the kernel)
    st.extend_from_slice(&pc.to_le_bytes());
    st.extend_from_slice(&0u32.to_le_bytes()); // cpsr
    st.extend_from_slice(&0u32.to_le_bytes()); // pad
    let mut b = Vec::new();
    b.extend_from_slice(&LC_UNIXTHREAD.to_le_bytes());
    b.extend_from_slice(&(16u32 + st.len() as u32).to_le_bytes());
    b.extend_from_slice(&ARM_THREAD_STATE64.to_le_bytes());
    b.extend_from_slice(&(st.len() as u32 / 4).to_le_bytes());
    b.extend_from_slice(&st);
    b
}

/// Write a Mach-O: aarch64=false means x86-64.
pub fn write_macho(m: &Merged, entry: &str, out: &str, aarch64: bool) -> Result<(), String> {
    let text_off = PAGE; // Code starts after a whole header page, matching real linker conventions.
    let text_len = m.text.len() as u64;
    let rodata_off = text_off + text_len;
    let text_end = rodata_off + m.rodata.len() as u64;
    let data_off = align_up(text_end, PAGE);
    let data_vmaddr = TEXT_VMADDR + data_off;
    let data_filesize = m.data.len() as u64;
    let data_vmsize = align_up(data_filesize + m.bss_len, PAGE);

    let vaddr = |sec: u8, off: u64| -> u64 {
        match sec {
            SEC_TEXT => TEXT_VMADDR + text_off + off,
            SEC_RODATA => TEXT_VMADDR + rodata_off + off,
            SEC_DATA => data_vmaddr + off,
            _ => data_vmaddr + data_filesize + off,
        }
    };

    let (esec, eoff) = m
        .sym(entry)
        .ok_or_else(|| format!("entry symbol '{}' not found", entry))?;
    let entry_va = vaddr(esec, eoff);

    // Relocation
    let mut text = m.text.clone();
    let mut rodata = m.rodata.clone();
    let mut data = m.data.clone();
    for (sec, off, sym, kind, addend) in m.fixups.iter() {
        let (ssec, soff) = m
            .sym(sym)
            .ok_or_else(|| format!("undefined symbol '{}'", sym))?;
        let s_addr = vaddr(ssec, soff) as i64;
        let p_addr = vaddr(*sec, *off) as i64;
        let buf = match *sec {
            SEC_TEXT => &mut text,
            SEC_RODATA => &mut rodata,
            _ => &mut data,
        };
        let o = *off as usize;
        match kind {
            FixKind::TpOff32 => return Err("thread-local storage is not supported for this output format".to_string()),
            FixKind::Abs32 => return Err("32-bit absolute relocation used in a 64-bit Mach-O target".into()),
            FixKind::Abs64 => {
                if o + 8 > buf.len() {
                    return Err("reloc out of range".into());
                }
                buf[o..o + 8].copy_from_slice(&((s_addr + addend) as u64).to_le_bytes());
            }
            FixKind::Pc32 | FixKind::Plt32 => {
                let v = s_addr + addend - (p_addr + 4);
                if v < i32::MIN as i64 || v > i32::MAX as i64 {
                    return Err(format!("reloc overflow for '{}'", sym));
                }
                if o + 4 > buf.len() {
                    return Err("reloc out of range".into());
                }
                buf[o..o + 4].copy_from_slice(&(v as i32).to_le_bytes());
            }
            FixKind::A64Call26 => {
                let word = u32::from_le_bytes(buf[o..o + 4].try_into().unwrap());
                let delta = s_addr + addend - p_addr;
                if delta % 4 != 0 || delta.abs() > (1 << 27) {
                    return Err(format!("call out of range for '{}'", sym));
                }
                let imm = ((delta >> 2) as u32) & 0x03FF_FFFF;
                buf[o..o + 4].copy_from_slice(&((word & 0xFC00_0000) | imm).to_le_bytes());
            }
            FixKind::A64AdrpHi21 => {
                let word = u32::from_le_bytes(buf[o..o + 4].try_into().unwrap());
                let v = ((s_addr + addend) & !0xFFF) - (p_addr & !0xFFF);
                let sh = (v >> 12) as u32;
                let nw = (word & 0x9F00_001F) | ((sh & 3) << 29) | (((sh >> 2) & 0x7FFFF) << 5);
                buf[o..o + 4].copy_from_slice(&nw.to_le_bytes());
            }
            FixKind::A64AddLo12 => {
                let word = u32::from_le_bytes(buf[o..o + 4].try_into().unwrap());
                let lo = ((s_addr + addend) & 0xFFF) as u32;
                buf[o..o + 4].copy_from_slice(&((word & 0xFFC0_03FF) | (lo << 10)).to_le_bytes());
            }
            FixKind::ArmCall24 | FixKind::ArmAddr16 => {
                return Err("ARM relocation used in a Mach-O target".to_string());
            }
        }
    }

    // Load commands
    let mut cmds: Vec<u8> = Vec::new();
    // __PAGEZERO
    cmds.extend_from_slice(&seg("__PAGEZERO", 0, TEXT_VMADDR, 0, 0, 0, 0, 0));
    // __TEXT: file header + code + read-only data
    let text_seg_size = 72 + 80;
    let mut tseg = seg("__TEXT", TEXT_VMADDR, data_off, 0, data_off, 5, 5, 1);
    tseg.extend_from_slice(&sect(
        "__text",
        "__TEXT",
        TEXT_VMADDR + text_off,
        text_len + m.rodata.len() as u64,
        text_off as u32,
        4,
        0x8000_0000,
    ));
    cmds.extend_from_slice(&tseg);
    // __DATA
    let nsects = if m.bss_len > 0 { 2 } else { 1 };
    let mut dseg = seg("__DATA", data_vmaddr, data_vmsize, data_off, data_filesize, 3, 3, nsects);
    dseg.extend_from_slice(&sect(
        "__data",
        "__DATA",
        data_vmaddr,
        data_filesize,
        data_off as u32,
        4,
        0,
    ));
    if m.bss_len > 0 {
        dseg.extend_from_slice(&sect(
            "__bss",
            "__DATA",
            data_vmaddr + data_filesize,
            m.bss_len,
            0,
            4,
            0x1, // S_ZEROFILL
        ));
    }
    cmds.extend_from_slice(&dseg);
    // Entry thread state
    cmds.extend_from_slice(&if aarch64 {
        unixthread_arm64(entry_va)
    } else {
        unixthread_x86_64(entry_va)
    });

    let _ = text_seg_size;

    let mut file: Vec<u8> = Vec::new();
    file.extend_from_slice(&MH_MAGIC_64.to_le_bytes());
    file.extend_from_slice(&(if aarch64 { CPU_TYPE_ARM64 } else { CPU_TYPE_X86_64 }).to_le_bytes());
    file.extend_from_slice(
        &(if aarch64 {
            CPU_SUBTYPE_ARM64_ALL
        } else {
            CPU_SUBTYPE_X86_64_ALL
        })
        .to_le_bytes(),
    );
    file.extend_from_slice(&MH_EXECUTE.to_le_bytes());
    file.extend_from_slice(&4u32.to_le_bytes()); // ncmds: pagezero/text/data/thread
    file.extend_from_slice(&(cmds.len() as u32).to_le_bytes());
    file.extend_from_slice(&0x1u32.to_le_bytes()); // MH_NOUNDEFS
    file.extend_from_slice(&0u32.to_le_bytes()); // reserved
    file.extend_from_slice(&cmds);
    if (file.len() as u64) > text_off {
        return Err("mach-o header overflow".into());
    }
    while (file.len() as u64) < text_off {
        file.push(0);
    }
    file.extend_from_slice(&text);
    file.extend_from_slice(&rodata);
    while (file.len() as u64) < data_off {
        file.push(0);
    }
    file.extend_from_slice(&data);

    std::fs::write(out, &file).map_err(|e| format!("cannot write '{}': {}", out, crate::io_text(&e)))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(out, std::fs::Permissions::from_mode(0o755));
    }
    Ok(())
}
