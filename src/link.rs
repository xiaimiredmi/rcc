// Linker: merge several Objects and write an ELF64 executable directly (without invoking ld).

use crate::assembler::{
    FixKind, Fixup, Object, SEC_BSS, SEC_DATA, SEC_RODATA, SEC_TBSS, SEC_TDATA, SEC_TEXT,
};
use std::collections::BTreeMap;

fn align_up(v: u64, a: u64) -> u64 {
    if a == 0 {
        return v;
    }
    (v + a - 1) / a * a
}

pub struct Merged {
    pub text: Vec<u8>,
    pub rodata: Vec<u8>,
    pub data: Vec<u8>,
    pub bss_len: u64,
    /// Thread-local initialisation image (.tdata), laid out in declaration order.
    pub tdata: Vec<u8>,
    /// Thread-local zero region (.tbss) length; it has no file image.
    pub tbss_len: u64,
    /// Alignment of the whole TLS block: the largest TLS object alignment.
    pub tls_align: u64,
    pub syms: BTreeMap<String, (u8, u64)>,
    pub fixups: Vec<(u8, u64, String, FixKind, i64)>,
    /// Source files referenced by `.file` directives; dbg_lines indexes into this.
    pub dbg_files: Vec<String>,
    /// (file index, offset into merged .text, source line) from `.loc`.
    pub dbg_lines: Vec<(u32, u64, u64)>,
}

impl Merged {
    pub fn sym(&self, name: &str) -> Option<(u8, u64)> {
        self.syms.get(name).copied()
    }

    pub fn has_tls(&self) -> bool {
        !self.tdata.is_empty() || self.tbss_len != 0
    }

    /// Unpadded length of the TLS block: the initialisation image plus the
    /// zero region. Objects are placed at `syms[name].1` inside this block.
    pub fn tls_memsz(&self) -> u64 {
        self.tdata.len() as u64 + self.tbss_len
    }

    /// Size the run-time TLS block actually occupies, which is what the thread
    /// pointer is displaced by. The System V variant II layout puts the thread
    /// pointer at the end of the block, so a symbol at block offset `off` is
    /// reached at `%fs:(off - tls_block_size)`.
    pub fn tls_block_size(&self) -> u64 {
        align_up(self.tls_memsz(), self.tls_align.max(1))
    }

    /// The link-time displacement of a TLS symbol (`R_X86_64_TPOFF32`).
    pub fn tpoff(&self, name: &str) -> Option<i64> {
        let (sec, off) = self.sym(name)?;
        if sec != SEC_TDATA && sec != SEC_TBSS {
            return None;
        }
        Some(off as i64 - self.tls_block_size() as i64)
    }
}

fn local_key(obj: usize, name: &str) -> String {
    if name.starts_with(".L.") {
        format!(".L{}->{}", obj, name)
    } else {
        name.to_string()
    }
}

pub fn merge(objs: &[Object]) -> Result<Merged, String> {
    let mut m = Merged {
        text: Vec::new(),
        rodata: Vec::new(),
        data: Vec::new(),
        bss_len: 0,
        tdata: Vec::new(),
        tbss_len: 0,
        tls_align: 1,
        syms: BTreeMap::new(),
        fixups: Vec::new(),
        dbg_files: Vec::new(),
        dbg_lines: Vec::new(),
    };
    // Per-object bases: [text, rodata, data, bss, tdata, tbss]
    let mut bases: Vec<[u64; 6]> = Vec::new();

    for o in objs {
        let t = m.text.len() as u64;
        m.text.extend_from_slice(&o.text);
        let r = m.rodata.len() as u64;
        m.rodata.extend_from_slice(&o.rodata);
        let d = m.data.len() as u64;
        m.data.extend_from_slice(&o.data);
        let b = m.bss_len;
        m.bss_len += o.bss.len() as u64;
        // TLS objects keep their own alignment inside the block
        let ta = align_up(m.tdata.len() as u64, o.tdata_align.max(1));
        while (m.tdata.len() as u64) < ta {
            m.tdata.push(0);
        }
        let tda = m.tdata.len() as u64;
        m.tdata.extend_from_slice(&o.tdata);
        let tba = align_up(m.tbss_len, o.tbss_align.max(1));
        m.tbss_len = tba + o.tbss.len() as u64;
        m.tls_align = m.tls_align.max(o.tdata_align).max(o.tbss_align);
        bases.push([t, r, d, b, tda, tba]);
        // ensure the start of the next object is aligned
        while m.text.len() % 16 != 0 {
            m.text.push(0);
        }
        while m.rodata.len() % 16 != 0 {
            m.rodata.push(0);
        }
        while m.data.len() % 16 != 0 {
            m.data.push(0);
        }
        m.bss_len = align_up(m.bss_len, 16);
    }

    for (i, o) in objs.iter().enumerate() {
        let base = bases[i];
        let tdata_len = m.tdata.len() as u64;
        for (name, (sec, off)) in o.labels.iter() {
            let g = match *sec {
                SEC_TEXT => base[0] + *off,
                SEC_RODATA => base[1] + *off,
                SEC_DATA => base[2] + *off,
                SEC_TDATA => base[4] + *off,
                SEC_TBSS => tdata_len + base[5] + *off,
                _ => base[3] + *off,
            };
            // .L.* are object-private labels (string constants, return stubs); different objects may reuse
            // the same names, so they must be namespaced by object index, otherwise a later object's references point at an earlier object's data
            let key = local_key(i, name);
            // Global symbols (non-.L.*) use the bare name with "last definition wins": user objects are
            // linked after the runtime, so a user-defined function with the same name (e.g. bsearch)
            // correctly overrides the built-in libc symbol, matching real libc interposition semantics.
            m.syms.insert(key, (*sec, g));
        }
    }

    for (i, o) in objs.iter().enumerate() {
        let base = bases[i];
        for f in o.fixups.iter() {
            let add = match f.sec {
                SEC_TEXT => base[0],
                SEC_RODATA => base[1],
                SEC_DATA => base[2],
                SEC_TDATA => base[4],
                SEC_TBSS => base[5],
                _ => base[3],
            };
            m.fixups
                .push((f.sec, add + f.off, local_key(i, &f.sym), f.kind, f.addend));
        }
    }

    for (i, o) in objs.iter().enumerate() {
        let base = bases[i];
        if o.line_info.is_empty() {
            continue;
        }
        let fidx = match &o.file_name {
            Some(f) => match m.dbg_files.iter().position(|x| x == f) {
                Some(j) => j as u32,
                None => {
                    m.dbg_files.push(f.clone());
                    (m.dbg_files.len() - 1) as u32
                }
            },
            None => 0,
        };
        for (off, line) in o.line_info.iter() {
            m.dbg_lines.push((fidx, base[0] + off, *line));
        }
    }
    Ok(m)
}

fn sleb128(mut v: i64, out: &mut Vec<u8>) {
    loop {
        let mut b = (v & 0x7f) as u8;
        v >>= 7;
        let done = (v == 0 && (b & 0x40) == 0) || (v == -1 && (b & 0x40) != 0);
        if !done {
            b |= 0x80;
        }
        out.push(b);
        if done {
            break;
        }
    }
}

fn uleb128(mut v: u64, out: &mut Vec<u8>) {
    loop {
        let mut b = (v & 0x7f) as u8;
        v >>= 7;
        if v != 0 {
            b |= 0x80;
        }
        out.push(b);
        if v == 0 {
            break;
        }
    }
}

/// Build a DWARF v4 `.debug_line` section: a function-level line table whose
/// addresses are absolute virtual addresses (valid for a non-PIE ET_EXEC).
fn build_debug_line(text_va: u64, files: &[String], lines: &[(u32, u64, u64)]) -> Vec<u8> {
    let mut prog: Vec<u8> = Vec::new();
    let mut prev = 1i64;
    for (_, off, line) in lines {
        prog.push(0); // DW_LNE (extended opcode)
        prog.push(9); // length = sub-opcode(1) + address(8)
        prog.push(2); // DW_LNE_set_address
        prog.extend_from_slice(&(text_va + off).to_le_bytes());
        let d = *line as i64 - prev;
        if d != 0 {
            prog.push(3); // DW_LNS_advance_line
            sleb128(d, &mut prog);
            prev = *line as i64;
        }
        prog.push(1); // DW_LNS_copy
    }
    prog.push(0); // DW_LNE (extended opcode)
    prog.push(1); // length = 1
    prog.push(1); // DW_LNE_end_sequence

    let mut h: Vec<u8> = Vec::new();
    h.extend_from_slice(&0u32.to_le_bytes()); // header_length placeholder
    h.push(1); // minimum_instruction_length
    h.push(1); // maximum_operations_per_instruction (DWARF4)
    h.push(1); // default_is_stmt
    h.push(0xFB); // line_base = -5
    h.push(14); // line_range
    h.push(13); // opcode_base
    h.extend_from_slice(&[0, 1, 1, 1, 1, 0, 0, 0, 1, 0, 0, 1]);
    h.push(0); // include_directories (empty)
    for f in files {
        h.extend_from_slice(f.as_bytes());
        h.push(0);
        uleb128(0, &mut h); // directory index
        uleb128(0, &mut h); // mtime
        uleb128(0, &mut h); // size
    }
    h.push(0); // end of file_names
    let hl = (h.len() - 4) as u32;
    h[0..4].copy_from_slice(&hl.to_le_bytes());

    let mut out: Vec<u8> = Vec::new();
    let unit_len = (2 + h.len() + prog.len()) as u32;
    out.extend_from_slice(&unit_len.to_le_bytes());
    out.extend_from_slice(&4u16.to_le_bytes()); // version
    out.extend_from_slice(&h);
    out.extend_from_slice(&prog);
    out
}

fn push_shdr(file: &mut Vec<u8>, name: u32, ty: u32, addr: u64, off: u64, size: u64, align: u64) {
    file.extend_from_slice(&name.to_le_bytes());
    file.extend_from_slice(&ty.to_le_bytes());
    file.extend_from_slice(&0u64.to_le_bytes()); // flags
    file.extend_from_slice(&addr.to_le_bytes());
    file.extend_from_slice(&off.to_le_bytes());
    file.extend_from_slice(&size.to_le_bytes());
    file.extend_from_slice(&0u32.to_le_bytes()); // link
    file.extend_from_slice(&0u32.to_le_bytes()); // info
    file.extend_from_slice(&align.to_le_bytes());
    file.extend_from_slice(&0u64.to_le_bytes()); // entsize
}

/// Write the merged result as a static ELF64 executable. Returns success.
pub fn write_elf(m: &Merged, entry: &str, out: &str) -> Result<(), String> {
    write_elf_machine(m, entry, out, 0x3E)
}

/// machine: 0x3E = x86-64, 0xB7 = AArch64
pub fn write_elf_machine(m: &Merged, entry: &str, out: &str, machine: u16) -> Result<(), String> {
    let base: u64 = 0x400000;
    let ehsize: u64 = 64;
    let phentsize: u64 = 56;
    let phnum: u64 = if m.has_tls() { 3 } else { 2 };
    let hdr_size = ehsize + phentsize * phnum;

    let text_va = base + align_up(hdr_size, 0x1000);
    let rodata_va = text_va + m.text.len() as u64;
    let seg1_end = align_up(rodata_va + m.rodata.len() as u64, 0x1000);
    let data_va = seg1_end;
    // Memory order in the writable segment: data, tdata, tbss, bss. The TLS
    // block is live memory here, because a static executable has exactly one
    // thread and no loader to build a block for it.
    let tls_va = align_up(data_va + m.data.len() as u64, m.tls_align.max(1));
    let tbss_va = tls_va + m.tdata.len() as u64;
    // The block is padded up to its alignment, and the two words right after it
    // form the thread control block: crt0 stores a self pointer there, which is
    // what %fs:0 reads. The thread pointer sits at the end of the padded block,
    // which is exactly what Merged::tpoff assumes.
    let block_end_va = tls_va + m.tls_block_size();
    let bss_va = align_up(block_end_va + 16, 16);
    let seg2_end = align_up(bss_va + m.bss_len, 0x1000);

    let vaddr = |sec: u8, off: u64| -> u64 {
        match sec {
            SEC_TEXT => text_va + off,
            SEC_RODATA => rodata_va + off,
            SEC_DATA => data_va + off,
            SEC_TDATA => tls_va + off,
            SEC_TBSS => tbss_va + off,
            _ => bss_va + off,
        }
    };

    // `_start` asks the kernel to point %fs at the TLS block, which needs the
    // block's end address: synthesise the symbol the crt0 refers to.
    let tls_end_va = block_end_va;
    let lookup = |name: &str| -> Option<(u8, u64)> {
        if name == "__rcc_tls_block_end" {
            return Some((SEC_DATA, tls_end_va - data_va));
        }
        m.sym(name)
    };

    let (esec, eoff) = m
        .sym(entry)
        .ok_or_else(|| format!("entry symbol '{}' not found (link a crt0 first)", entry))?;
    let entry_va = vaddr(esec, eoff);

    // apply relocations
    let mut text = m.text.clone();
    let mut rodata = m.rodata.clone();
    let mut data = m.data.clone();
    let mut tdata = m.tdata.clone();

    for (sec, off, sym, kind, addend) in m.fixups.iter() {
        let (ssec, soff) = lookup(sym).ok_or_else(|| format!("undefined symbol '{}'", sym))?;
        let s_addr = vaddr(ssec, soff) as i64;
        let p_addr = vaddr(*sec, *off) as i64;
        let value = match kind {
            FixKind::TpOff32 => {
                m.tpoff(sym).ok_or_else(|| {
                    match m.sym(sym) {
                        Some((s, _)) => format!(
                            "'{}' is not a thread-local symbol (it lives in section {})",
                            sym, s
                        ),
                        None => format!("'{}' is not a thread-local symbol (not defined)", sym),
                    }
                })? + addend
            }
            FixKind::Abs64 | FixKind::Abs32 | FixKind::Pc32 | FixKind::Plt32 => {
                if ssec == SEC_TDATA || ssec == SEC_TBSS {
                    return Err(format!(
                        "the address of the thread-local object '{}' is not a link-time constant",
                        sym
                    ));
                }
                match kind {
                    FixKind::Pc32 | FixKind::Plt32 => s_addr + addend - (p_addr + 4),
                    _ => s_addr + addend,
                }
            }
            FixKind::A64Call26 | FixKind::A64AdrpHi21 | FixKind::A64AddLo12 | FixKind::ArmCall24 | FixKind::ArmAddr16 => s_addr + addend,
        };
        let buf: &mut Vec<u8> = match *sec {
            SEC_TEXT => &mut text,
            SEC_RODATA => &mut rodata,
            SEC_DATA => &mut data,
            SEC_TDATA => &mut tdata,
            _ => return Err("relocation in bss".to_string()),
        };
        let o = *off as usize;
        match kind {
            FixKind::TpOff32 => {
                if value < i32::MIN as i64 || value > i32::MAX as i64 {
                    return Err(format!("thread-local offset out of range for '{}'", sym));
                }
                if o + 4 > buf.len() {
                    return Err("relocation out of range".to_string());
                }
                buf[o..o + 4].copy_from_slice(&(value as i32).to_le_bytes());
            }
            FixKind::Abs64 => {
                if o + 8 > buf.len() {
                    return Err("relocation out of range".to_string());
                }
                buf[o..o + 8].copy_from_slice(&(value as u64).to_le_bytes());
            }
            FixKind::Abs32 => {
                if o + 4 > buf.len() {
                    return Err("relocation out of range".to_string());
                }
                buf[o..o + 4].copy_from_slice(&(value as i32).to_le_bytes());
            }
            FixKind::Pc32 | FixKind::Plt32 => {
                if value < i32::MIN as i64 || value > i32::MAX as i64 {
                    return Err(format!("relocation overflow for '{}'", sym));
                }
                if o + 4 > buf.len() {
                    return Err("relocation out of range".to_string());
                }
                buf[o..o + 4].copy_from_slice(&(value as i32).to_le_bytes());
            }
            FixKind::A64Call26 => {
                if o + 4 > buf.len() {
                    return Err("relocation out of range".to_string());
                }
                let word = u32::from_le_bytes(buf[o..o + 4].try_into().unwrap());
                let delta = value - p_addr;
                if delta % 4 != 0 || delta.abs() > (1 << 27) {
                    return Err(format!("call out of range for '{}'", sym));
                }
                let imm = ((delta >> 2) as u32) & 0x03FF_FFFF;
                let nw = (word & 0xFC00_0000) | imm;
                buf[o..o + 4].copy_from_slice(&nw.to_le_bytes());
            }
            FixKind::A64AdrpHi21 => {
                if o + 4 > buf.len() {
                    return Err("relocation out of range".to_string());
                }
                let word = u32::from_le_bytes(buf[o..o + 4].try_into().unwrap());
                let delta = (value & !0xFFF) - (p_addr & !0xFFF);
                let v = delta >> 12;
                let immlo = (v & 3) as u32;
                let immhi = ((v >> 2) & 0x7FFFF) as u32;
                let nw = (word & 0x9F00_001F) | (immlo << 29) | (immhi << 5);
                buf[o..o + 4].copy_from_slice(&nw.to_le_bytes());
            }
            FixKind::A64AddLo12 => {
                if o + 4 > buf.len() {
                    return Err("relocation out of range".to_string());
                }
                let word = u32::from_le_bytes(buf[o..o + 4].try_into().unwrap());
                let lo = (value & 0xFFF) as u32;
                let nw = (word & 0xFFC0_03FF) | (lo << 10);
                buf[o..o + 4].copy_from_slice(&nw.to_le_bytes());
            }
            FixKind::ArmCall24 | FixKind::ArmAddr16 => {
                return Err("ARM relocation used in a non-ARM target".to_string());
            }
        }
    }

    // assemble the file
    let mut file: Vec<u8> = Vec::new();

    // ELF header
    let mut eh = [0u8; 64];
    eh[0..4].copy_from_slice(&[0x7F, b'E', b'L', b'F']);
    eh[4] = 2; // 64-bit
    eh[5] = 1; // little endian
    eh[6] = 1; // version
    eh[7] = 0;
    eh[16..18].copy_from_slice(&2u16.to_le_bytes()); // ET_EXEC
    eh[18..20].copy_from_slice(&machine.to_le_bytes()); // 0x3E=x86-64, 0xB7=aarch64
    eh[20..24].copy_from_slice(&1u32.to_le_bytes());
    eh[24..32].copy_from_slice(&entry_va.to_le_bytes());
    eh[32..40].copy_from_slice(&ehsize.to_le_bytes()); // e_phoff
    eh[40..48].copy_from_slice(&0u64.to_le_bytes()); // e_shoff
    eh[48..52].copy_from_slice(&0u32.to_le_bytes());
    eh[52..54].copy_from_slice(&(ehsize as u16).to_le_bytes());
    eh[54..56].copy_from_slice(&(phentsize as u16).to_le_bytes());
    eh[56..58].copy_from_slice(&(phnum as u16).to_le_bytes());
    eh[58..60].copy_from_slice(&0u16.to_le_bytes());
    eh[60..62].copy_from_slice(&0u16.to_le_bytes());
    eh[62..64].copy_from_slice(&0u16.to_le_bytes());
    file.extend_from_slice(&eh);

    let seg1_filesz = rodata_va + rodata.len() as u64 - base;
    let seg2_filesz = tls_va + tdata.len() as u64 - data_va;
    // AArch64: the kernel/qemu places the initial SP at the end of the image; without a reserved stack region,
    // main's stack frame would overwrite the tail of the last global array in bss. Reserve a 1 MiB stack region here.
    let stack_reserve: u64 = if machine == 0xB7 { 1 << 20 } else { 0 };
    let seg2_memsz = bss_va + m.bss_len - data_va + stack_reserve;

    let ph = |p_type: u32, flags: u32, off: u64, va: u64, filesz: u64, memsz: u64| -> [u8; 56] {
        let mut b = [0u8; 56];
        b[0..4].copy_from_slice(&p_type.to_le_bytes());
        b[4..8].copy_from_slice(&flags.to_le_bytes());
        b[8..16].copy_from_slice(&off.to_le_bytes());
        b[16..24].copy_from_slice(&va.to_le_bytes());
        b[24..32].copy_from_slice(&va.to_le_bytes());
        b[32..40].copy_from_slice(&filesz.to_le_bytes());
        b[40..48].copy_from_slice(&memsz.to_le_bytes());
        b[48..56].copy_from_slice(&0x1000u64.to_le_bytes());
        b
    };

    file.extend_from_slice(&ph(1, 5, 0, base, seg1_filesz, seg1_filesz)); // R+X
    file.extend_from_slice(&ph(1, 6, data_va - base, data_va, seg2_filesz, seg2_memsz)); // RW
    if m.has_tls() {
        let mut tls = ph(
            7,
            4,
            tls_va - base,
            tls_va,
            m.tdata.len() as u64,
            m.tls_memsz(),
        );
        tls[48..56].copy_from_slice(&m.tls_align.max(1).to_le_bytes());
        file.extend_from_slice(&tls); // PT_TLS
    }

    while file.len() as u64 % 0x1000 != 0 {
        file.push(0);
    }
    file.extend_from_slice(&text);
    file.extend_from_slice(&rodata);
    while (file.len() as u64) < data_va - base {
        file.push(0);
    }
    file.extend_from_slice(&data);
    while (file.len() as u64) < tls_va - base {
        file.push(0);
    }
    file.extend_from_slice(&tdata);
    let _ = seg2_end;

    // -g: append a DWARF .debug_line section plus a minimal section-header
    // table (.debug_line + .shstrtab) so gdb/readelf can locate it. The line
    // program uses absolute virtual addresses, so the section itself need not
    // be loaded (sh_addr 0).
    if !m.dbg_lines.is_empty() {
        let mut dbg = build_debug_line(text_va, &m.dbg_files, &m.dbg_lines);

        let mut shstr: Vec<u8> = vec![0];
        shstr.extend_from_slice(b".debug_line");
        shstr.push(0);
        let n_debug_line = 1u32;
        let n_shstrtab = shstr.len() as u32;
        shstr.extend_from_slice(b".shstrtab");
        shstr.push(0);

        while file.len() % 8 != 0 {
            file.push(0);
        }
        let dbg_off = file.len() as u64;
        let dbg_size = dbg.len() as u64;
        file.append(&mut dbg);

        let shstr_off = file.len() as u64;
        let shstr_size = shstr.len() as u64;
        file.extend_from_slice(&shstr);

        while file.len() % 8 != 0 {
            file.push(0);
        }
        let sh_off = file.len() as u64;

        push_shdr(&mut file, 0, 0, 0, 0, 0, 0); // NULL
        push_shdr(&mut file, n_debug_line, 1, 0, dbg_off, dbg_size, 1);
        push_shdr(&mut file, n_shstrtab, 3, 0, shstr_off, shstr_size, 1);

        file[40..48].copy_from_slice(&sh_off.to_le_bytes()); // e_shoff
        file[58..60].copy_from_slice(&64u16.to_le_bytes()); // e_shentsize
        file[60..62].copy_from_slice(&3u16.to_le_bytes()); // e_shnum
        file[62..64].copy_from_slice(&2u16.to_le_bytes()); // e_shstrndx
    }

    std::fs::write(out, &file).map_err(|e| format!("cannot write '{}': {}", out, crate::io_text(&e)))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(out, std::fs::Permissions::from_mode(0o755));
    }
    Ok(())
}
// ===================== ELF32 (i386) =====================

/// 32-bit x86 static executable (ET_EXEC, load base 0x08048000)
pub fn write_elf32(m: &Merged, entry: &str, out: &str) -> Result<(), String> {
    let base: u64 = 0x0804_8000;
    let ehsize: u64 = 52;
    let phentsize: u64 = 32;
    let phnum: u64 = 2;
    let hdr_size = ehsize + phentsize * phnum;

    let text_va = base + align_up(hdr_size, 0x1000);
    let rodata_va = text_va + m.text.len() as u64;
    let seg1_end = align_up(rodata_va + m.rodata.len() as u64, 0x1000);
    let data_va = seg1_end;
    let bss_va = data_va + m.data.len() as u64;

    let vaddr = |sec: u8, off: u64| -> u64 {
        match sec {
            SEC_TEXT => text_va + off,
            SEC_RODATA => rodata_va + off,
            SEC_DATA => data_va + off,
            _ => bss_va + off,
        }
    };

    let (esec, eoff) = m
        .sym(entry)
        .ok_or_else(|| format!("entry symbol '{}' not found (link a crt0 first)", entry))?;
    let entry_va = vaddr(esec, eoff);

    let mut text = m.text.clone();
    let mut rodata = m.rodata.clone();
    let mut data = m.data.clone();

    for (sec, off, sym, kind, addend) in m.fixups.iter() {
        let (ssec, soff) = m
            .sym(sym)
            .ok_or_else(|| format!("undefined symbol '{}'", sym))?;
        let s_addr = vaddr(ssec, soff) as i64;
        let p_addr = vaddr(*sec, *off) as i64;
        let value = match kind {
            FixKind::TpOff32 => return Err("thread-local storage is not supported for this output format".to_string()),
            FixKind::Abs64 | FixKind::Abs32 => s_addr + addend,
            FixKind::Pc32 | FixKind::Plt32 => s_addr + addend - (p_addr + 4),
            FixKind::A64Call26 | FixKind::A64AdrpHi21 | FixKind::A64AddLo12 | FixKind::ArmCall24 | FixKind::ArmAddr16 => {
                return Err("AArch64 relocation used in an i386 target".to_string());
            }
        };
        let buf: &mut Vec<u8> = match *sec {
            SEC_TEXT => &mut text,
            SEC_RODATA => &mut rodata,
            SEC_DATA => &mut data,
            _ => return Err("relocation in bss".to_string()),
        };
        let o = *off as usize;
        match kind {
            FixKind::TpOff32 => return Err("thread-local storage is not supported for this output format".to_string()),
            FixKind::Abs64 => {
                if o + 8 > buf.len() {
                    return Err("relocation out of range".to_string());
                }
                buf[o..o + 8].copy_from_slice(&(value as u64).to_le_bytes());
            }
            FixKind::Abs32 | FixKind::Pc32 | FixKind::Plt32 => {
                if value < i32::MIN as i64 || value > i32::MAX as i64 {
                    return Err(format!("relocation overflow for '{}'", sym));
                }
                if o + 4 > buf.len() {
                    return Err("relocation out of range".to_string());
                }
                buf[o..o + 4].copy_from_slice(&(value as i32).to_le_bytes());
            }
            FixKind::A64Call26 | FixKind::A64AdrpHi21 | FixKind::A64AddLo12 | FixKind::ArmCall24 | FixKind::ArmAddr16 => unreachable!(),
        }
    }

    let mut file: Vec<u8> = Vec::new();
    let mut eh = [0u8; 52];
    eh[0..4].copy_from_slice(&[0x7F, b'E', b'L', b'F']);
    eh[4] = 1; // 32-bit
    eh[5] = 1; // little endian
    eh[6] = 1;
    eh[16..18].copy_from_slice(&2u16.to_le_bytes()); // ET_EXEC
    eh[18..20].copy_from_slice(&3u16.to_le_bytes()); // EM_386
    eh[20..24].copy_from_slice(&1u32.to_le_bytes());
    eh[24..28].copy_from_slice(&(entry_va as u32).to_le_bytes());
    eh[28..32].copy_from_slice(&(ehsize as u32).to_le_bytes()); // e_phoff
    eh[32..36].copy_from_slice(&0u32.to_le_bytes()); // e_shoff
    eh[40..42].copy_from_slice(&(ehsize as u16).to_le_bytes());
    eh[42..44].copy_from_slice(&(phentsize as u16).to_le_bytes());
    eh[44..46].copy_from_slice(&(phnum as u16).to_le_bytes());
    file.extend_from_slice(&eh);

    let seg1_filesz = rodata_va + rodata.len() as u64 - base;
    let seg2_filesz = data.len() as u64;
    let seg2_memsz = bss_va + m.bss_len - data_va;

    let ph = |p_type: u32, flags: u32, off: u64, va: u64, filesz: u64, memsz: u64| -> [u8; 32] {
        let mut b = [0u8; 32];
        b[0..4].copy_from_slice(&p_type.to_le_bytes());
        b[4..8].copy_from_slice(&(off as u32).to_le_bytes());
        b[8..12].copy_from_slice(&(va as u32).to_le_bytes());
        b[12..16].copy_from_slice(&(va as u32).to_le_bytes());
        b[16..20].copy_from_slice(&(filesz as u32).to_le_bytes());
        b[20..24].copy_from_slice(&(memsz as u32).to_le_bytes());
        b[24..28].copy_from_slice(&flags.to_le_bytes());
        b[28..32].copy_from_slice(&0x1000u32.to_le_bytes());
        b
    };

    file.extend_from_slice(&ph(1, 5, 0, base, seg1_filesz, seg1_filesz)); // R+X
    file.extend_from_slice(&ph(1, 6, data_va - base, data_va, seg2_filesz, seg2_memsz)); // RW

    while file.len() as u64 % 0x1000 != 0 {
        file.push(0);
    }
    file.extend_from_slice(&text);
    file.extend_from_slice(&rodata);
    while (file.len() as u64) < data_va - base {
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

/// 32-bit ARM ELF (EM_ARM=40, EABI5 hard-float VFP).
pub fn write_elf_arm32(m: &Merged, entry: &str, out: &str) -> Result<(), String> {
    let base: u64 = 0x0001_0000;
    let ehsize: u64 = 52;
    let phentsize: u64 = 32;
    let phnum: u64 = 2;
    let hdr_size = ehsize + phentsize * phnum;

    let text_va = base + align_up(hdr_size, 0x1000);
    let rodata_va = text_va + m.text.len() as u64;
    // The data/stack segment starts at 1 MiB: the 1 MiB __rcc_stack bss reserved by crt must not be packed
    // into the low addresses right after the text, otherwise in the 32-bit low image the bss wraps around and overlaps the RX text segment addresses.
    let data_va: u64 = 0x100000;
    let bss_va = data_va + m.data.len() as u64;

    let vaddr = |sec: u8, off: u64| -> u64 {
        match sec {
            SEC_TEXT => text_va + off,
            SEC_RODATA => rodata_va + off,
            SEC_DATA => data_va + off,
            _ => bss_va + off,
        }
    };

    let (esec, eoff) = m
        .sym(entry)
        .ok_or_else(|| format!("entry symbol '{}' not found (link a crt0 first)", entry))?;
    let entry_va = vaddr(esec, eoff);

    let mut text = m.text.clone();
    let mut rodata = m.rodata.clone();
    let mut data = m.data.clone();

    for f in m.fixups.iter() {
        let (sec, off, sym, kind, addend) = f;
        let (ssec, soff) = m
            .sym(sym)
            .ok_or_else(|| format!("undefined symbol '{}'", sym))?;
        let s_addr = vaddr(ssec, soff) as i64;
        let p_addr = vaddr(*sec, *off) as i64;
        match kind {
            FixKind::Abs32 | FixKind::Abs64 => {
                let buf: &mut Vec<u8> = match *sec {
                    SEC_TEXT => &mut text,
                    SEC_RODATA => &mut rodata,
                    SEC_DATA => &mut data,
                    _ => return Err("relocation in bss".to_string()),
                };
                let o = *off as usize;
                if *kind == FixKind::Abs32 {
                    if o + 4 > buf.len() {
                        return Err("relocation out of range".to_string());
                    }
                    buf[o..o + 4].copy_from_slice(&(s_addr as i32).to_le_bytes());
                } else if o + 8 <= buf.len() {
                    buf[o..o + 8].copy_from_slice(&(s_addr as u64).to_le_bytes());
                }
            }
            FixKind::ArmCall24 => {
                let offset = s_addr - (p_addr + 8);
                if offset % 4 != 0 || offset.abs() > (1 << 25) {
                    return Err(format!("ARM call out of range to '{}'", sym));
                }
                let imm = ((offset / 4) as u32) & 0x00FFFFFF;
                let o = *off as usize;
                let word = u32::from_le_bytes(text[o..o + 4].try_into().unwrap());
                let nw = (word & 0xFF000000) | imm;
                text[o..o + 4].copy_from_slice(&nw.to_le_bytes());
            }
            FixKind::ArmAddr16 => {
                let o = *off as usize;
                let w0 = u32::from_le_bytes(text[o..o + 4].try_into().unwrap());
                let w1 = u32::from_le_bytes(text[o + 4..o + 8].try_into().unwrap());
                let low = (s_addr as u32) & 0xFFFF;
                let high = ((s_addr as u32) >> 16) & 0xFFFF;
                let n0 = (w0 & 0xFFF0F000) | ((low >> 12) << 16) | (low & 0xFFF);
                let n1 = (w1 & 0xFFF0F000) | ((high >> 12) << 16) | (high & 0xFFF);
                text[o..o + 4].copy_from_slice(&n0.to_le_bytes());
                text[o + 4..o + 8].copy_from_slice(&n1.to_le_bytes());
            }
            _ => return Err("unsupported relocation kind for ARMv7 target".to_string()),
        }
    }

    let mut file: Vec<u8> = Vec::new();
    let mut eh = [0u8; 52];
    eh[0..4].copy_from_slice(&[0x7F, b'E', b'L', b'F']);
    eh[4] = 1; // 32-bit
    eh[5] = 1; // little endian
    eh[6] = 1;
    eh[16..18].copy_from_slice(&2u16.to_le_bytes()); // ET_EXEC
    eh[18..20].copy_from_slice(&40u16.to_le_bytes()); // EM_ARM
    eh[20..24].copy_from_slice(&1u32.to_le_bytes());
    eh[24..28].copy_from_slice(&(entry_va as u32).to_le_bytes());
    eh[28..32].copy_from_slice(&(ehsize as u32).to_le_bytes()); // e_phoff
    eh[32..36].copy_from_slice(&0u32.to_le_bytes()); // e_shoff
    // e_flags: EF_ARM_EABI_VER5 | EF_ARM_ABI_FLOAT_HARD
    eh[36..40].copy_from_slice(&0x0500_0400u32.to_le_bytes());
    eh[40..42].copy_from_slice(&(ehsize as u16).to_le_bytes());
    eh[42..44].copy_from_slice(&(phentsize as u16).to_le_bytes());
    eh[44..46].copy_from_slice(&(phnum as u16).to_le_bytes());
    file.extend_from_slice(&eh);

    let seg1_filesz = rodata_va + rodata.len() as u64 - base;
    let seg2_filesz = data.len() as u64;
    let seg2_memsz = bss_va + m.bss_len - data_va;

    let ph = |p_type: u32, flags: u32, off: u64, va: u64, filesz: u64, memsz: u64| -> [u8; 32] {
        let mut b = [0u8; 32];
        b[0..4].copy_from_slice(&p_type.to_le_bytes());
        b[4..8].copy_from_slice(&(off as u32).to_le_bytes());
        b[8..12].copy_from_slice(&(va as u32).to_le_bytes());
        b[12..16].copy_from_slice(&(va as u32).to_le_bytes());
        b[16..20].copy_from_slice(&(filesz as u32).to_le_bytes());
        b[20..24].copy_from_slice(&(memsz as u32).to_le_bytes());
        b[24..28].copy_from_slice(&flags.to_le_bytes());
        b[28..32].copy_from_slice(&0x1000u32.to_le_bytes());
        b
    };

    file.extend_from_slice(&ph(1, 5, 0, base, seg1_filesz, seg1_filesz)); // R+X
    file.extend_from_slice(&ph(1, 6, data_va - base, data_va, seg2_filesz, seg2_memsz)); // RW

    while file.len() as u64 % 0x1000 != 0 {
        file.push(0);
    }
    file.extend_from_slice(&text);
    file.extend_from_slice(&rodata);
    while (file.len() as u64) < data_va - base {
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

// ===================== PE32+ (Windows) =====================

pub const SEC_IDATA: u8 = 4;

const KERNEL32_IMPORTS: [&str; 23] = [
    "ExitProcess",
    "GetStdHandle",
    "WriteFile",
    "ReadFile",
    "CreateFileA",
    "CloseHandle",
    "FlushFileBuffers",
    "Sleep",
    "DeleteFileA",
    "MoveFileA",
    "SetFilePointer",
    "GetLastError",
    "GetModuleHandleA",
    "GetCommandLineA",
    "GetTickCount64",
    "GetTickCount",
    "QueryPerformanceCounter",
    "QueryPerformanceFrequency",
    "LoadLibraryA",
    "GetProcAddress",
    "FreeLibrary",
    "MultiByteToWideChar",
    "GetEnvironmentStringsA",
];

// A GUI program needs the window manager, so the PE writer imports from
// user32.dll and gdi32.dll as well. Every name below gets an IAT slot whether
// or not the program calls it; an unused slot costs eight bytes of .idata and
// one thunk the loader never touches.
const USER32_IMPORTS: [&str; 42] = [
    "MessageBoxA",
    "MessageBeep",
    "RegisterClassA",
    "RegisterClassExA",
    "UnregisterClassA",
    "CreateWindowExA",
    "DestroyWindow",
    "ShowWindow",
    "UpdateWindow",
    "SetWindowTextA",
    "GetWindowTextA",
    "GetMessageA",
    "PeekMessageA",
    "TranslateMessage",
    "DispatchMessageA",
    "PostQuitMessage",
    "PostMessageA",
    "SendMessageA",
    "DefWindowProcA",
    "InvalidateRect",
    "BeginPaint",
    "EndPaint",
    "GetClientRect",
    "GetDC",
    "ReleaseDC",
    "SetTimer",
    "KillTimer",
    "LoadCursorA",
    "LoadIconA",
    "GetSystemMetrics",
    "DrawTextA",
    "SetFocus",
    "FindWindowA",
    "GetCursorPos",
    "SetCursorPos",
    "ShowCursor",
    "SetCapture",
    "ReleaseCapture",
    "ClipCursor",
    "ClientToScreen",
    "SetWindowPos",
    "SetProcessDPIAware",
];

const GDI32_IMPORTS: [&str; 18] = [
    "TextOutA",
    "SetTextColor",
    "SetBkColor",
    "SetBkMode",
    "GetStockObject",
    "CreateSolidBrush",
    "SelectObject",
    "DeleteObject",
    "Rectangle",
    "Ellipse",
    "MoveToEx",
    "LineTo",
    "CreateDIBSection",
    "CreateCompatibleDC",
    "DeleteDC",
    "BitBlt",
    "StretchDIBits",
    "SetStretchBltMode",
];

const UCRT_IMPORTS: [&str; 114] = [
    "__acrt_iob_func",
    "__stdio_common_vfprintf",
    "__stdio_common_vfwprintf",
    "__stdio_common_vfprintf_s",
    "__stdio_common_vfwprintf_s",
    "__stdio_common_vsprintf",
    "__stdio_common_vsprintf_s",
    "__stdio_common_vsnprintf_s",
    "__stdio_common_vsprintf_p",
    "__stdio_common_vfscanf",
    "__stdio_common_vfwscanf",
    "__stdio_common_vsscanf",
    "__stdio_common_vswscanf",
    "malloc",
    "calloc",
    "realloc",
    "free",
    "exit",
    "_exit",
    "_Exit",
    "abort",
    "strtod",
    "strtof",
    "strtold",
    "strtol",
    "strtoul",
    "strtoll",
    "strtoull",
    "qsort",
    "bsearch",
    "abs",
    "labs",
    "llabs",
    "div",
    "ldiv",
    "lldiv",
    "clock",
    "strftime",
    "sin",
    "cos",
    "tan",
    "asin",
    "acos",
    "atan",
    "atan2",
    "sqrt",
    "pow",
    "exp",
    "log",
    "log10",
    "floor",
    "ceil",
    "fmod",
    "fabs",
    "round",
    "trunc",
    "memcpy",
    "memset",
    "memmove",
    "memcmp",
    "memchr",
    "strlen",
    "strcpy",
    "strncpy",
    "strcat",
    "strncat",
    "strcmp",
    "strncmp",
    "strchr",
    "strrchr",
    "strstr",
    "strerror",
    "_errno",
    "_open",
    "_read",
    "_write",
    "_close",
    "signal",
    "raise",
    "setlocale",
    "localeconv",

    "__stdio_common_vfprintf_p",
    "__stdio_common_vfwprintf_p",
    "__stdio_common_vswprintf",
    "__stdio_common_vswprintf_s",
    "__stdio_common_vswprintf_p",
    "__stdio_common_vsnwprintf_s",
    "__acrt_locale_get_ctype_array_value",
    "_hypotf",
    "_hypot",
    "_chgsign",
    "_chgsignf",
    "_copysignf",
    "_logbf",
    "_nextafterf",
    "_scalbf",
    "sqrtf",
    "sqrt",
    "fabs",
    "powf",
    "floorf",
    "ceilf",
    "sinf",
    "cosf",
    "tanf",
    "expf",
    "logf",
    "log10f",
    "fmodf",
    "roundf",
    "truncf",
    "_except1",
    "_dclass",
    "_dtest",];
/// (DLL name, imported names) in the order the import descriptors are written.
fn import_groups() -> [(&'static str, &'static [&'static str]); 4] {
    [
        ("kernel32.dll", &KERNEL32_IMPORTS),
        ("user32.dll", &USER32_IMPORTS),
        ("gdi32.dll", &GDI32_IMPORTS),
        ("ucrtbase.dll", &UCRT_IMPORTS),
    ]
}

/// Import only the names the image actually references. A PE resolves every
/// entry of every descriptor at load time, so carrying names nobody calls turns
/// an unused API into a startup failure; it also keeps .idata small.
fn import_plan(m: &Merged) -> Vec<(&'static str, Vec<&'static str>)> {
    let mut out: Vec<(&'static str, Vec<&'static str>)> = Vec::new();
    for (dll, names) in import_groups().iter() {
        let used: Vec<&'static str> = names
            .iter()
            .filter(|n| {
                if m.syms.contains_key(**n) {
                    return false;
                }
                m.fixups.iter().any(|(_, _, sym, _, _)| {
                    let bare = sym.strip_prefix("__imp_").unwrap_or(sym.as_str());
                    bare == **n
                })
            })
            .copied()
            .collect();
        if !used.is_empty() {
            out.push((*dll, used));
        }
    }
    out
}

/// One six-byte jump per imported name, placed at the end of .text. A call to
/// `MessageBoxA` compiles to a direct `call`, so the symbol has to resolve to
/// code, not to a slot in .idata; the stub is that code and it hops through the
/// IAT. `__imp_<name>` keeps the raw slot address for hand-written assembly that
/// dereferences it itself.
fn import_stubs(
    iat_syms: &[(String, u64)],
    stub_base: u64,
    image_base: u64,
    text_rva: u64,
    idata_rva: u64,
    pe32: bool,
) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    for (i, (_, slot)) in iat_syms.iter().enumerate() {
        let stub_va = image_base + text_rva + stub_base + i as u64 * 6;
        let target = image_base + idata_rva + *slot;
        out.push(0xFF);
        out.push(0x25);
        if pe32 {
            out.extend_from_slice(&((target & 0xFFFF_FFFF) as u32).to_le_bytes());
        } else {
            let disp = target as i64 - (stub_va as i64 + 6);
            out.extend_from_slice(&(disp as i32).to_le_bytes());
        }
    }
    out
}

fn rva_align(v: u64, a: u64) -> u64 {
    align_up(v, a)
}

/// Build the import directory. When `pe32` is true the thunk entries are 32-bit (PE32), otherwise 64-bit (PE32+).
/// Layout: one import descriptor per DLL plus a zero terminator, then every ILT
/// block, then every IAT block laid out back to back so the IAT directory can
/// describe them as one range.
fn build_idata(
    idata_rva: u64,
    pe32: bool,
    groups: &[(&'static str, Vec<&'static str>)],
) -> (Vec<u8>, Vec<(String, u64)>, u64, u64) {
    let ent = if pe32 { 4u64 } else { 8 };
    let ndesc = groups.len() as u64;
    let desc_bytes = (ndesc + 1) * 20;
    let mut ilt_off = desc_bytes;
    let mut iat_off = ilt_off;
    for (_, names) in groups.iter() {
        iat_off += (names.len() as u64 + 1) * ent;
    }
    let mut hn_off = iat_off;
    for (_, names) in groups.iter() {
        hn_off += (names.len() as u64 + 1) * ent;
    }

    let mut hint_names: Vec<(u64, Vec<u8>)> = Vec::new();
    for (_, names) in groups.iter() {
        for name in names.iter() {
            let mut b = Vec::new();
            b.extend_from_slice(&0u16.to_le_bytes());
            b.extend_from_slice(name.as_bytes());
            b.push(0);
            if b.len() % 2 == 1 {
                b.push(0);
            }
            hint_names.push((hn_off, b));
            hn_off += hint_names.last().unwrap().1.len() as u64;
        }
    }

    let mut dll_offs: Vec<u64> = Vec::new();
    let mut dll_bytes: Vec<Vec<u8>> = Vec::new();
    for (dll, _) in groups.iter() {
        let mut d = dll.as_bytes().to_vec();
        d.push(0);
        if (hn_off + d.len() as u64) % 2 == 1 {
            d.push(0);
        }
        dll_offs.push(hn_off);
        hn_off += d.len() as u64;
        dll_bytes.push(d);
    }

    let total = hn_off as usize;
    let mut buf = vec![0u8; total];

    let put32 = |buf: &mut Vec<u8>, off: u64, v: u32| {
        let o = off as usize;
        buf[o..o + 4].copy_from_slice(&v.to_le_bytes());
    };
    let put_ent = |buf: &mut Vec<u8>, off: u64, v: u64| {
        let o = off as usize;
        if pe32 {
            buf[o..o + 4].copy_from_slice(&(v as u32).to_le_bytes());
        } else {
            buf[o..o + 8].copy_from_slice(&v.to_le_bytes());
        }
    };

    // Descriptors, ILT and IAT blocks, in group order.
    let mut cur_ilt = desc_bytes;
    let mut cur_iat = iat_off;
    let mut hn = 0usize;
    let mut iat_syms: Vec<(String, u64)> = Vec::new();
    for (gi, (_, names)) in groups.iter().enumerate() {
        let d_off = gi as u64 * 20;
        put32(&mut buf, d_off, (idata_rva + cur_ilt) as u32);
        put32(&mut buf, d_off + 12, (idata_rva + dll_offs[gi]) as u32);
        put32(&mut buf, d_off + 16, (idata_rva + cur_iat) as u32);
        for (k, name) in names.iter().enumerate() {
            let (hnoff, _) = hint_names[hn + k];
            let ent_addr = (idata_rva + hnoff) as u64;
            put_ent(&mut buf, cur_ilt + k as u64 * ent, ent_addr);
            put_ent(&mut buf, cur_iat + k as u64 * ent, ent_addr);
            iat_syms.push(((*name).to_string(), cur_iat + k as u64 * ent));
        }
        hn += names.len();
        cur_ilt += (names.len() as u64 + 1) * ent;
        cur_iat += (names.len() as u64 + 1) * ent;
    }

    for (off, bytes) in hint_names.iter() {
        let o = *off as usize;
        buf[o..o + bytes.len()].copy_from_slice(bytes);
    }
    for (i, d) in dll_bytes.iter().enumerate() {
        let o = dll_offs[i] as usize;
        buf[o..o + d.len()].copy_from_slice(d);
    }
    let iat_entries: u64 = groups
        .iter()
        .map(|(_, names)| names.len() as u64 + 1)
        .sum();
    (buf, iat_syms, iat_off, iat_entries)
}

pub fn write_pe(m: &Merged, entry: &str, out: &str) -> Result<(), String> {
    let image_base: u64 = 0x140000000;
    let sec_align: u64 = 0x1000;
    let file_align: u64 = 0x200;

    let _placeholder = 0u64;
    let nsec = 3usize;
    let hdr_size = 0x40 + 4 + 20 + 240 + (nsec as u64 * 40);
    let size_of_headers = rva_align(hdr_size, file_align);

    let text_rva = sec_align;
    // The .text section holds both code and read-only data, so the raw size must count both,
    // otherwise the later resize would truncate rodata (string constants)
    let stub_base = (m.text.len() + m.rodata.len()) as u64;
    let stub_len = 6u64 * import_plan(m).iter().map(|(_, n)| n.len() as u64).sum::<u64>();
    let text_raw_size = rva_align(stub_base + stub_len, file_align).max(file_align);
    // Note: rodata is appended to the end of .text, so .data's RVA must skip rodata,
    // otherwise .data's virtual address would cover the string constants (manifesting as printf printing nothing)
    let text_vsize = stub_base + stub_len;
    let data_rva = rva_align(text_rva + text_vsize, sec_align);
    let data_raw_size = rva_align(m.data.len() as u64, file_align);
    let data_vsize = m.data.len() as u64 + m.bss_len;
    let idata_rva = rva_align(data_rva + data_vsize.max(1), sec_align);

    let plan = import_plan(m);
    let (idata, iat_syms, iat_off, iat_entries) = build_idata(idata_rva, false, &plan);
    let idata_raw_size = rva_align(idata.len() as u64, file_align).max(file_align);
    let image_size = rva_align(idata_rva + idata.len() as u64, sec_align);

    // add the IAT symbols; a name the program itself defines keeps its definition
    let mut syms = m.syms.clone();
    for (i, (name, off)) in iat_syms.iter().enumerate() {
        if !syms.contains_key(name) {
            syms.insert(name.clone(), (SEC_TEXT, stub_base + i as u64 * 6));
        }
        syms.insert(format!("__imp_{}", name), (SEC_IDATA, *off));
    }

    let vaddr = |sec: u8, off: u64| -> u64 {
        match sec {
            SEC_TEXT => image_base + text_rva + off,
            SEC_RODATA => image_base + text_rva + m.text.len() as u64 + off,
            SEC_DATA => image_base + data_rva + off,
            SEC_BSS => image_base + data_rva + m.data.len() as u64 + off,
            _ => image_base + idata_rva + off,
        }
    };

    let (esec, eoff) = syms
        .get(entry)
        .copied()
        .ok_or_else(|| format!("entry '{}' not found", entry))?;
    if esec != SEC_TEXT {
        return Err("entry point must be code".to_string());
    }
    let entry_rva = text_rva + eoff;

    // merge text/rodata into one section (rodata immediately follows text)
    let stubs = import_stubs(&iat_syms, stub_base, image_base, text_rva, idata_rva, image_base == 0x400000);
    let mut text = m.text.clone();
    text.extend_from_slice(&m.rodata);
    text.extend_from_slice(&stubs);
    text.resize(text_raw_size as usize, 0);
    let mut data = m.data.clone();
    if data_raw_size > 0 {
        data.resize(data_raw_size as usize, 0);
    }

    for (sec, off, sym, kind, addend) in m.fixups.iter() {
        let (ssec, soff) = syms
            .get(sym)
            .copied()
            .ok_or_else(|| format!("undefined symbol '{}'", sym))?;
        let s_addr = vaddr(ssec, soff) as i64;
        let p_addr = vaddr(*sec, *off) as i64;
        let value = match kind {
            FixKind::TpOff32 => return Err("thread-local storage is not supported for this output format".to_string()),
            FixKind::Abs64 | FixKind::Abs32 => s_addr + addend,
            FixKind::Pc32 | FixKind::Plt32 => s_addr + addend - (p_addr + 4),
            FixKind::A64Call26 | FixKind::A64AdrpHi21 | FixKind::A64AddLo12 | FixKind::ArmCall24 | FixKind::ArmAddr16 => s_addr + addend,
        };
        let buf: &mut Vec<u8> = match *sec {
            SEC_TEXT | SEC_RODATA => &mut text,
            SEC_DATA => &mut data,
            _ => return Err("relocation in bss/idata".to_string()),
        };
        let o = *off as usize;
        match kind {
            FixKind::TpOff32 => return Err("thread-local storage is not supported for this output format".to_string()),
            FixKind::Abs64 => {
                if o + 8 > buf.len() {
                    return Err("reloc out of range".to_string());
                }
                buf[o..o + 8].copy_from_slice(&(value as u64).to_le_bytes());
            }
            FixKind::Pc32 | FixKind::Plt32 => {
                if value < i32::MIN as i64 || value > i32::MAX as i64 {
                    return Err(format!("reloc overflow '{}'", sym));
                }
                if o + 4 > buf.len() {
                    return Err("reloc out of range".to_string());
                }
                buf[o..o + 4].copy_from_slice(&(value as i32).to_le_bytes());
            }
            FixKind::Abs32 => {
                if value < i32::MIN as i64 || value > i32::MAX as i64 {
                    return Err(format!("reloc overflow '{}'", sym));
                }
                if o + 4 > buf.len() {
                    return Err("reloc out of range".to_string());
                }
                buf[o..o + 4].copy_from_slice(&(value as i32).to_le_bytes());
            }
            FixKind::A64Call26 | FixKind::A64AdrpHi21 | FixKind::A64AddLo12 | FixKind::ArmCall24 | FixKind::ArmAddr16 => {
                return Err("AArch64 relocation used in a PE target".to_string());
            }
        }
    }

    let mut f: Vec<u8> = Vec::new();
    // DOS header
    let mut dos = [0u8; 0x40];
    dos[0] = b'M';
    dos[1] = b'Z';
    dos[0x3C..0x40].copy_from_slice(&0x40u32.to_le_bytes());
    f.extend_from_slice(&dos);
    f.extend_from_slice(b"PE\0\0");

    // COFF header
    let coff_off = f.len();
    f.extend_from_slice(&0x8664u16.to_le_bytes()); // machine AMD64
    f.extend_from_slice(&(nsec as u16).to_le_bytes());
    f.extend_from_slice(&0u32.to_le_bytes()); // timestamp
    f.extend_from_slice(&0u32.to_le_bytes()); // symtab
    f.extend_from_slice(&0u32.to_le_bytes()); // nsyms
    f.extend_from_slice(&240u16.to_le_bytes()); // optional header size
    f.extend_from_slice(&0x0022u16.to_le_bytes()); // characteristics: exec | large addr

    // Optional header
    let opt_off = f.len();
    let mut opt = vec![0u8; 240];
    let p16 = |b: &mut Vec<u8>, o: usize, v: u16| b[o..o + 2].copy_from_slice(&v.to_le_bytes());
    let p32 = |b: &mut Vec<u8>, o: usize, v: u32| b[o..o + 4].copy_from_slice(&v.to_le_bytes());
    let p64 = |b: &mut Vec<u8>, o: usize, v: u64| b[o..o + 8].copy_from_slice(&v.to_le_bytes());
    p16(&mut opt, 0x00, 0x20B); // PE32+
    opt[0x02] = 1;
    p32(&mut opt, 0x04, text_raw_size as u32);
    p32(&mut opt, 0x08, (data_raw_size + idata_raw_size) as u32);
    p32(&mut opt, 0x0C, 0);
    p32(&mut opt, 0x10, entry_rva as u32);
    p32(&mut opt, 0x14, text_rva as u32);
    p64(&mut opt, 0x18, image_base);
    p32(&mut opt, 0x20, sec_align as u32);
    p32(&mut opt, 0x24, file_align as u32);
    p16(&mut opt, 0x28, 6);
    p16(&mut opt, 0x2A, 0);
    p16(&mut opt, 0x2C, 0);
    p16(&mut opt, 0x2E, 0);
    p16(&mut opt, 0x30, 6);
    p16(&mut opt, 0x32, 0);
    p32(&mut opt, 0x34, 0);
    p32(&mut opt, 0x38, image_size as u32);
    p32(&mut opt, 0x3C, size_of_headers as u32);
    p32(&mut opt, 0x40, 0);
    p16(&mut opt, 0x44, 3); // console
    p16(&mut opt, 0x46, 0x8100); // no relocation table, disable ASLR
    p64(&mut opt, 0x48, 0x100000);
    p64(&mut opt, 0x50, 0x1000);
    p64(&mut opt, 0x58, 0x100000);
    p64(&mut opt, 0x60, 0x1000);
    p32(&mut opt, 0x68, 0);
    p32(&mut opt, 0x6C, 16);
    // data directories: [1] import, [12] IAT
    let dd = 0x70;
    p32(&mut opt, dd + 8, idata_rva as u32);
    p32(&mut opt, dd + 12, 80u32);
    p32(&mut opt, dd + 12 * 8, (idata_rva + iat_off) as u32);
    p32(&mut opt, dd + 12 * 8 + 4, (iat_entries as u32) * 8);
    f.extend_from_slice(&opt);

    // Section headers
    let mut sec_hdrs = Vec::new();
    let mk = |name: &str, vsize: u64, rva: u64, rawsize: u64, rawptr: u64, chars: u32| -> Vec<u8> {
        let mut b = vec![0u8; 40];
        let nb = name.as_bytes();
        b[..nb.len().min(8)].copy_from_slice(&nb[..nb.len().min(8)]);
        b[8..12].copy_from_slice(&(vsize as u32).to_le_bytes());
        b[12..16].copy_from_slice(&(rva as u32).to_le_bytes());
        b[16..20].copy_from_slice(&(rawsize as u32).to_le_bytes());
        b[20..24].copy_from_slice(&(rawptr as u32).to_le_bytes());
        b[36..40].copy_from_slice(&chars.to_le_bytes());
        b
    };
    let text_raw_ptr = size_of_headers;
    let data_raw_ptr = text_raw_ptr + text_raw_size;
    let idata_raw_ptr = data_raw_ptr + data_raw_size;
    sec_hdrs.extend_from_slice(&mk(
        ".text",
        text_vsize,
        text_rva,
        text_raw_size,
        text_raw_ptr,
        0x60000020,
    ));
    sec_hdrs.extend_from_slice(&mk(
        ".data",
        data_vsize,
        data_rva,
        data_raw_size,
        data_raw_ptr,
        0xC0000040,
    ));
    sec_hdrs.extend_from_slice(&mk(
        ".idata",
        idata.len() as u64,
        idata_rva,
        idata_raw_size,
        idata_raw_ptr,
        // Must be writable: the loader patches the resolved function
        // addresses into the IAT. Wine writes anyway even into a read-only
        // section (which is why this looked fine under wine for so long), but
        // real Windows cannot patch it, so the first call *IAT jumps into the
        // name table: the program exits instantly with no output at all.
        0xC0000040,
    ));
    f.extend_from_slice(&sec_hdrs);
    let _ = coff_off;
    let _ = opt_off;

    while (f.len() as u64) < size_of_headers {
        f.push(0);
    }
    f.extend_from_slice(&text);
    f.extend_from_slice(&data);
    f.extend_from_slice(&idata);
    while f.len() as u64 % file_align != 0 {
        f.push(0);
    }

    std::fs::write(out, &f).map_err(|e| format!("cannot write '{}': {}", out, crate::io_text(&e)))?;
    Ok(())
}

/// Write a 32-bit Windows PE32 executable (machine 0x14C, optional header magic
/// 0x10B, 32-bit ImageBase / stack/heap fields, 4-byte IAT entries). The import table goes
/// through msvcrt.dll (whose exports forward to kernel32); section characteristics match PE32+.
pub fn write_pe32(m: &Merged, entry: &str, out: &str) -> Result<(), String> {
    let image_base: u64 = 0x00400000;
    let sec_align: u64 = 0x1000;
    let file_align: u64 = 0x200;

    let nsec = 3usize;
    let opt_size: u64 = 0xE0; // PE32 optional header: 0x60 + 16*8
    let hdr_size = 0x40 + 4 + 20 + opt_size + (nsec as u64 * 40);
    let size_of_headers = rva_align(hdr_size, file_align);

    let text_rva = sec_align;
    let stub_base = (m.text.len() + m.rodata.len()) as u64;
    let stub_len = 6u64 * import_plan(m).iter().map(|(_, n)| n.len() as u64).sum::<u64>();
    let text_raw_size = rva_align(stub_base + stub_len, file_align).max(file_align);
    let text_vsize = stub_base + stub_len;
    let data_rva = rva_align(text_rva + text_vsize, sec_align);
    let data_raw_size = rva_align(m.data.len() as u64, file_align);
    let data_vsize = m.data.len() as u64 + m.bss_len;
    let idata_rva = rva_align(data_rva + data_vsize.max(1), sec_align);

    // All 8 imported functions are kernel32 APIs; wine 6.0's msvcrt.dll does not implement these
    // forwarding stubs, so they cannot be resolved via msvcrt, hence import directly from kernel32.dll.
    let plan = import_plan(m);
    let (idata, iat_syms, iat_off, iat_entries) = build_idata(idata_rva, true, &plan);
    let idata_raw_size = rva_align(idata.len() as u64, file_align).max(file_align);
    let image_size = rva_align(idata_rva + idata.len() as u64, sec_align);

    let mut syms = m.syms.clone();
    for (i, (name, off)) in iat_syms.iter().enumerate() {
        if !syms.contains_key(name) {
            syms.insert(name.clone(), (SEC_TEXT, stub_base + i as u64 * 6));
        }
        syms.insert(format!("__imp_{}", name), (SEC_IDATA, *off));
    }

    let vaddr = |sec: u8, off: u64| -> u64 {
        match sec {
            SEC_TEXT => image_base + text_rva + off,
            SEC_RODATA => image_base + text_rva + m.text.len() as u64 + off,
            SEC_DATA => image_base + data_rva + off,
            SEC_BSS => image_base + data_rva + m.data.len() as u64 + off,
            _ => image_base + idata_rva + off,
        }
    };

    let (esec, eoff) = syms
        .get(entry)
        .copied()
        .ok_or_else(|| format!("entry '{}' not found", entry))?;
    if esec != SEC_TEXT {
        return Err("entry point must be code".to_string());
    }
    let entry_rva = text_rva + eoff;

    // merge text/rodata into one section (rodata immediately follows text)
    let stubs = import_stubs(&iat_syms, stub_base, image_base, text_rva, idata_rva, image_base == 0x400000);
    let mut text = m.text.clone();
    text.extend_from_slice(&m.rodata);
    text.extend_from_slice(&stubs);
    text.resize(text_raw_size as usize, 0);
    let mut data = m.data.clone();
    if data_raw_size > 0 {
        data.resize(data_raw_size as usize, 0);
    }

    for (sec, off, sym, kind, addend) in m.fixups.iter() {
        let (ssec, soff) = syms
            .get(sym)
            .copied()
            .ok_or_else(|| format!("undefined symbol '{}'", sym))?;
        let s_addr = vaddr(ssec, soff) as i64;
        let p_addr = vaddr(*sec, *off) as i64;
        let value = match kind {
            FixKind::TpOff32 => return Err("thread-local storage is not supported for this output format".to_string()),
            FixKind::Abs64 | FixKind::Abs32 => s_addr + addend,
            FixKind::Pc32 | FixKind::Plt32 => s_addr + addend - (p_addr + 4),
            FixKind::A64Call26 | FixKind::A64AdrpHi21 | FixKind::A64AddLo12 | FixKind::ArmCall24 | FixKind::ArmAddr16 => {
                return Err("AArch64 relocation used in a PE32 target".to_string());
            }
        };
        let buf: &mut Vec<u8> = match *sec {
            SEC_TEXT | SEC_RODATA => &mut text,
            SEC_DATA => &mut data,
            _ => return Err("relocation in bss/idata".to_string()),
        };
        let o = *off as usize;
        match kind {
            FixKind::TpOff32 => return Err("thread-local storage is not supported for this output format".to_string()),
            FixKind::Abs64 => {
                return Err("64-bit relocation used in a PE32 target".to_string());
            }
            FixKind::Pc32 | FixKind::Plt32 | FixKind::Abs32 => {
                if value < i32::MIN as i64 || value > i32::MAX as i64 {
                    return Err(format!("reloc overflow '{}'", sym));
                }
                if o + 4 > buf.len() {
                    return Err("reloc out of range".to_string());
                }
                buf[o..o + 4].copy_from_slice(&(value as i32).to_le_bytes());
            }
            FixKind::A64Call26 | FixKind::A64AdrpHi21 | FixKind::A64AddLo12 | FixKind::ArmCall24 | FixKind::ArmAddr16 => unreachable!(),
        }
    }

    let mut f: Vec<u8> = Vec::new();
    // DOS header
    let mut dos = [0u8; 0x40];
    dos[0] = b'M';
    dos[1] = b'Z';
    dos[0x3C..0x40].copy_from_slice(&0x40u32.to_le_bytes());
    f.extend_from_slice(&dos);
    f.extend_from_slice(b"PE\0\0");

    // COFF header
    f.extend_from_slice(&0x014Cu16.to_le_bytes()); // machine i386
    f.extend_from_slice(&(nsec as u16).to_le_bytes());
    f.extend_from_slice(&0u32.to_le_bytes()); // timestamp
    f.extend_from_slice(&0u32.to_le_bytes()); // symtab
    f.extend_from_slice(&0u32.to_le_bytes()); // nsyms
    f.extend_from_slice(&(opt_size as u16).to_le_bytes()); // optional header size
    f.extend_from_slice(&0x0022u16.to_le_bytes()); // characteristics: exec | stripped

    // Optional header (PE32)
    let mut opt = vec![0u8; opt_size as usize];
    let p16 = |b: &mut Vec<u8>, o: usize, v: u16| b[o..o + 2].copy_from_slice(&v.to_le_bytes());
    let p32 = |b: &mut Vec<u8>, o: usize, v: u32| b[o..o + 4].copy_from_slice(&v.to_le_bytes());
    p16(&mut opt, 0x00, 0x10B); // PE32
    opt[0x02] = 1;
    p32(&mut opt, 0x04, text_raw_size as u32);
    p32(&mut opt, 0x08, (data_raw_size + idata_raw_size) as u32);
    p32(&mut opt, 0x0C, 0);
    p32(&mut opt, 0x10, entry_rva as u32);
    p32(&mut opt, 0x14, text_rva as u32);
    p32(&mut opt, 0x18, data_rva as u32); // BaseOfData (PE32 only)
    p32(&mut opt, 0x1C, image_base as u32); // ImageBase (32-bit)
    p32(&mut opt, 0x20, sec_align as u32);
    p32(&mut opt, 0x24, file_align as u32);
    p16(&mut opt, 0x28, 6);
    p16(&mut opt, 0x2A, 0);
    p16(&mut opt, 0x2C, 0);
    p16(&mut opt, 0x2E, 0);
    p16(&mut opt, 0x30, 6);
    p16(&mut opt, 0x32, 0);
    p32(&mut opt, 0x34, 0);
    p32(&mut opt, 0x38, image_size as u32);
    p32(&mut opt, 0x3C, size_of_headers as u32);
    p32(&mut opt, 0x40, 0);
    p16(&mut opt, 0x44, 3); // console
    p16(&mut opt, 0x46, 0x8100); // no relocations, NX compatible
    p32(&mut opt, 0x48, 0x100000); // SizeOfStackReserve
    p32(&mut opt, 0x4C, 0x1000); // SizeOfStackCommit
    p32(&mut opt, 0x50, 0x100000); // SizeOfHeapReserve
    p32(&mut opt, 0x54, 0x1000); // SizeOfHeapCommit
    p32(&mut opt, 0x58, 0); // LoaderFlags
    p32(&mut opt, 0x5C, 16); // NumberOfRvaAndSizes
    // data directories: [1] import, [12] IAT
    let dd = 0x60;
    p32(&mut opt, dd + 8, idata_rva as u32);
    p32(&mut opt, dd + 12, 80u32);
    p32(&mut opt, dd + 12 * 8, (idata_rva + iat_off) as u32);
    p32(&mut opt, dd + 12 * 8 + 4, (iat_entries as u32) * 4);
    f.extend_from_slice(&opt);

    // Section headers
    let mk = |name: &str, vsize: u64, rva: u64, rawsize: u64, rawptr: u64, chars: u32| -> Vec<u8> {
        let mut b = vec![0u8; 40];
        let nb = name.as_bytes();
        b[..nb.len().min(8)].copy_from_slice(&nb[..nb.len().min(8)]);
        b[8..12].copy_from_slice(&(vsize as u32).to_le_bytes());
        b[12..16].copy_from_slice(&(rva as u32).to_le_bytes());
        b[16..20].copy_from_slice(&(rawsize as u32).to_le_bytes());
        b[20..24].copy_from_slice(&(rawptr as u32).to_le_bytes());
        b[36..40].copy_from_slice(&chars.to_le_bytes());
        b
    };
    let text_raw_ptr = size_of_headers;
    let data_raw_ptr = text_raw_ptr + text_raw_size;
    let idata_raw_ptr = data_raw_ptr + data_raw_size;
    let mut sec_hdrs = Vec::new();
    sec_hdrs.extend_from_slice(&mk(
        ".text",
        text_vsize,
        text_rva,
        text_raw_size,
        text_raw_ptr,
        0x60000020,
    ));
    sec_hdrs.extend_from_slice(&mk(
        ".data",
        data_vsize,
        data_rva,
        data_raw_size,
        data_raw_ptr,
        0xC0000040,
    ));
    sec_hdrs.extend_from_slice(&mk(
        ".idata",
        idata.len() as u64,
        idata_rva,
        idata_raw_size,
        idata_raw_ptr,
        // Writable: the loader patches resolved addresses into the IAT.
        0xC0000040,
    ));
    f.extend_from_slice(&sec_hdrs);

    while (f.len() as u64) < size_of_headers {
        f.push(0);
    }
    f.extend_from_slice(&text);
    f.extend_from_slice(&data);
    f.extend_from_slice(&idata);
    while f.len() as u64 % file_align != 0 {
        f.push(0);
    }

    std::fs::write(out, &f).map_err(|e| format!("cannot write '{}': {}", out, crate::io_text(&e)))?;
    Ok(())
}

/// Write a single Object as an ELF64 **relocatable object file** (ET_REL),
/// for consumption by gcc/ld/our own linker. `rcc -c` goes through this path, no external assembler needed.
/// Append another object's text to `dst`, shifting its labels, and keep its
/// global names. Used to fold the runtime's self-contained helpers into a single
/// `-c` object, where they stay local because their `.globl` lines are dropped.
/// The source must be text-only, which is all the atomic helpers are.
pub fn absorb_text(dst: &mut Object, src: Object) {
    let base = dst.text.len() as u64;
    dst.text.extend_from_slice(&src.text);
    for (name, (sec, off)) in src.labels.iter() {
        if *sec == SEC_TEXT {
            dst.labels.insert(name.clone(), (SEC_TEXT, base + *off));
            if src.globals.contains(name) {
                dst.globals.insert(name.clone());
            }
        }
    }
    for f in src.fixups.iter() {
        let mut f2 = f.clone();
        f2.off += base;
        dst.fixups.push(f2);
    }
}

/// Relocatable ELF object for the x86-64 System V target.
pub fn write_rel_elf(obj: &Object, out: &str) -> Result<(), String> {
    write_rel_elf_machine(obj, crate::codegen::Abi::SysV, out)
}

/// Relocatable ELF object for any supported Linux target. 64-bit targets carry
/// RELA sections with an explicit addend, 32-bit ones use REL and keep the
/// addend in the field itself, as the psABI defines.
pub fn write_rel_elf_machine(
    obj: &Object,
    abi: crate::codegen::Abi,
    out: &str,
) -> Result<(), String> {
    use crate::codegen::Abi;
    let (emachine, is32, eflags, arch_name) = match abi {
        Abi::SysV => (62u16, false, 0u32, "x86-64"),
        Abi::A64 => (183u16, false, 0u32, "aarch64"),
        Abi::I386 => (3u16, true, 0u32, "i386"),
        Abi::Arm7 => (40u16, true, 0x0500_0400u32, "armv7"),
        _ => return Err("this target has no ELF object format".to_string()),
    };
    let has_tls = !obj.tdata.is_empty() || !obj.tbss.is_empty();
    if has_tls && is32 {
        return Err("thread-local storage is not supported in a 32-bit ELF object".to_string());
    }
    let has_arm_attr = abi == Abi::Arm7;
    let shn_tdata = 12u16;
    let shn_tbss = 13u16;
    let shn_rela_tdata = 14u16;
    let shn_arm_attr = 15u16;

    let mut shstr: Vec<u8> = vec![0];
    let mut add_shname = |s: &mut Vec<u8>, n: &str| -> u32 {
        let off = s.len() as u32;
        s.extend_from_slice(n.as_bytes());
        s.push(0);
        off
    };
    let rel_prefix = if is32 { ".rel" } else { ".rela" };
    let n_text = add_shname(&mut shstr, ".text");
    let n_rodata = add_shname(&mut shstr, ".rodata");
    let n_data = add_shname(&mut shstr, ".data");
    let n_bss = add_shname(&mut shstr, ".bss");
    let n_symtab = add_shname(&mut shstr, ".symtab");
    let n_strtab = add_shname(&mut shstr, ".strtab");
    let n_shstrtab = add_shname(&mut shstr, ".shstrtab");
    let n_rel_text = add_shname(&mut shstr, &format!("{}.text", rel_prefix));
    let n_rel_rodata = add_shname(&mut shstr, &format!("{}.rodata", rel_prefix));
    let n_rel_data = add_shname(&mut shstr, &format!("{}.data", rel_prefix));
    let n_note = add_shname(&mut shstr, ".note.GNU-stack");
    let n_tdata = add_shname(&mut shstr, ".tdata");
    let n_tbss = add_shname(&mut shstr, ".tbss");
    let n_rela_tdata = add_shname(&mut shstr, &format!("{}.tdata", rel_prefix));
    let n_arm_attr = add_shname(&mut shstr, ".ARM.attributes");

    let shndx_of = |sec: u8| -> u16 {
        match sec {
            SEC_TEXT => 1,
            SEC_RODATA => 2,
            SEC_DATA => 3,
            SEC_BSS => 4,
            SEC_TDATA => shn_tdata,
            SEC_TBSS => shn_tbss,
            _ => 0,
        }
    };

    // symbol table: locals first, globals after (required by ELF), undefined last
    let mut strtab: Vec<u8> = vec![0];
    let mut add_str = |s: &mut Vec<u8>, n: &str| -> u32 {
        let off = s.len() as u32;
        s.extend_from_slice(n.as_bytes());
        s.push(0);
        off
    };

    let mut locals: Vec<(&String, u8, u64)> = Vec::new();
    let mut globals: Vec<(&String, u8, u64)> = Vec::new();
    for (name, (sec, off)) in obj.labels.iter() {
        if obj.globals.contains(name) {
            globals.push((name, *sec, *off));
        } else {
            locals.push((name, *sec, *off));
        }
    }
    let mut undef: Vec<&String> = obj
        .fixups
        .iter()
        .filter(|f| !obj.labels.contains_key(&f.sym))
        .map(|f| &f.sym)
        .collect();
    undef.sort();
    undef.dedup();

    let sym_entsize = if is32 { 16usize } else { 24usize };
    let mut idx: BTreeMap<String, u32> = BTreeMap::new();
    let mut symtab: Vec<u8> = vec![0u8; sym_entsize];
    let mut next = 1u32;
    let mut emit_sym = |symtab: &mut Vec<u8>,
                        strtab: &mut Vec<u8>,
                        add_str: &mut dyn FnMut(&mut Vec<u8>, &str) -> u32,
                        name: &str,
                        bind: u8,
                        sec: u8,
                        off: u64,
                        shndx: u16| {
        let no = add_str(strtab, name);
        let ty = if sec == SEC_TEXT {
            2u8
        } else if sec == SEC_TDATA || sec == SEC_TBSS {
            6u8
        } else {
            1u8
        };
        let mut e = Vec::with_capacity(sym_entsize);
        e.extend_from_slice(&no.to_le_bytes());
        if is32 {
            e.extend_from_slice(&(off as u32).to_le_bytes());
            e.extend_from_slice(&0u32.to_le_bytes());
            e.push((bind << 4) | ty);
            e.push(0);
            e.extend_from_slice(&shndx.to_le_bytes());
        } else {
            e.push((bind << 4) | ty);
            e.push(0);
            e.extend_from_slice(&shndx.to_le_bytes());
            e.extend_from_slice(&off.to_le_bytes());
            e.extend_from_slice(&0u64.to_le_bytes());
        }
        symtab.extend_from_slice(&e);
    };
    for (name, sec, off) in locals.iter() {
        idx.insert((*name).clone(), next);
        next += 1;
        emit_sym(&mut symtab, &mut strtab, &mut add_str, name, 0, *sec, *off, shndx_of(*sec));
    }
    let first_global = next;
    for (name, sec, off) in globals.iter() {
        idx.insert((*name).clone(), next);
        next += 1;
        emit_sym(&mut symtab, &mut strtab, &mut add_str, name, 1, *sec, *off, shndx_of(*sec));
    }
    for name in undef.iter() {
        idx.insert((*name).clone(), next);
        next += 1;
        emit_sym(&mut symtab, &mut strtab, &mut add_str, name, 1, 255, 0, 0);
    }

    // bodies get the 32-bit REL addends patched in place
    let mut bodies: [Vec<u8>; 4] = [
        obj.text.clone(),
        obj.rodata.clone(),
        obj.data.clone(),
        obj.tdata.clone(),
    ];
    let mut rel: [Vec<u8>; 4] = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    let mut rel_entries: [usize; 4] = [0, 0, 0, 0];
    for f in obj.fixups.iter() {
        let si = match idx.get(&f.sym) {
            Some(v) => *v,
            None => return Err(format!("internal: missing symbol '{}'", f.sym)),
        };
        let slot = match f.sec {
            SEC_TEXT => 0,
            SEC_RODATA => 1,
            SEC_DATA => 2,
            SEC_TDATA => 3,
            _ => return Err("relocation in a section that cannot hold one".to_string()),
        };
        let entries: Vec<(u64, u32)> = match (abi, f.kind) {
            (Abi::SysV, FixKind::Abs64) => vec![(f.off, 1)],
            (Abi::SysV, FixKind::Abs32) => vec![(f.off, 10)],
            (Abi::SysV, FixKind::Pc32) => vec![(f.off, 2)],
            (Abi::SysV, FixKind::Plt32) => vec![(f.off, 4)],
            (Abi::SysV, FixKind::TpOff32) => vec![(f.off, 23)],
            (Abi::A64, FixKind::A64Call26) => vec![(f.off, 283)],
            (Abi::A64, FixKind::A64AdrpHi21) => vec![(f.off, 275)],
            (Abi::A64, FixKind::A64AddLo12) => vec![(f.off, 277)],
            (Abi::A64, FixKind::Abs64) => vec![(f.off, 257)],
            (Abi::I386, FixKind::Pc32) | (Abi::I386, FixKind::Plt32) => vec![(f.off, 2)],
            (Abi::I386, FixKind::Abs32) => vec![(f.off, 1)],
            (Abi::Arm7, FixKind::ArmCall24) => vec![(f.off, 28)],
            (Abi::Arm7, FixKind::Abs32) => vec![(f.off, 2)],
            (Abi::Arm7, FixKind::ArmAddr16) => vec![(f.off, 43), (f.off + 4, 44)],
            _ => {
                return Err(format!(
                    "relocation for '{}' is not supported in a {} object",
                    f.sym, arch_name
                ))
            }
        };
        // the addend a 32-bit REL entry reads back, or the explicit RELA addend
        let addend = match (abi, f.kind) {
            (Abi::SysV, FixKind::Pc32) | (Abi::SysV, FixKind::Plt32) => f.addend - 4,
            (Abi::SysV, _) => f.addend,
            (Abi::I386, FixKind::Pc32) | (Abi::I386, FixKind::Plt32) => f.addend - 4,
            (Abi::I386, FixKind::Abs32) => f.addend,
            (Abi::Arm7, _) => {
                if f.addend != 0 {
                    return Err(format!(
                        "relocation for '{}' carries an addend, which ARM REL objects cannot hold",
                        f.sym
                    ));
                }
                0
            }
            _ => f.addend,
        };
        if is32 && !matches!(f.kind, FixKind::ArmAddr16 | FixKind::ArmCall24) {
            let o = f.off as usize;
            if o + 4 > bodies[slot].len() {
                return Err("reloc out of range".to_string());
            }
            let a = match i32::try_from(addend) {
                Ok(v) => v,
                Err(_) => return Err("reloc addend out of range".to_string()),
            };
            bodies[slot][o..o + 4].copy_from_slice(&a.to_le_bytes());
        }
        for (off, ty) in entries.iter() {
            if is32 {
                rel[slot].extend_from_slice(&(*off as u32).to_le_bytes());
                rel[slot].extend_from_slice(&((si << 8) | ty).to_le_bytes());
            } else {
                rel[slot].extend_from_slice(&off.to_le_bytes());
                rel[slot].extend_from_slice(&(((si as u64) << 32) | *ty as u64).to_le_bytes());
                rel[slot].extend_from_slice(&addend.to_le_bytes());
            }
            rel_entries[slot] += 1;
        }
    }

    // .ARM.attributes: the file says it is ARMv7-A code with the hard-float
    // calling convention, which is what the backend emits
    let mut arm_attr: Vec<u8> = Vec::new();
    if has_arm_attr {
        let mut attrs: Vec<u8> = Vec::new();
        attrs.push(6);
        attrs.push(10); // Tag_CPU_arch = v7
        attrs.push(7);
        attrs.push(b'A'); // Tag_CPU_arch_profile
        attrs.push(8);
        attrs.push(1); // Tag_ARM_ISA_use
        attrs.push(10);
        attrs.push(3); // Tag_FP_arch = VFPv3
        attrs.push(28);
        attrs.push(1); // Tag_ABI_VFP_args = hard float
        let mut file_attrs: Vec<u8> = Vec::new();
        file_attrs.push(1); // Tag_File
        file_attrs.extend_from_slice(&((1 + 4 + attrs.len()) as u32).to_le_bytes());
        file_attrs.extend_from_slice(&attrs);
        let mut sub: Vec<u8> = Vec::new();
        sub.push(b'A');
        let body_len = 4 + 6 + file_attrs.len();
        sub.extend_from_slice(&(body_len as u32).to_le_bytes());
        sub.extend_from_slice(b"aeabi\0");
        sub.extend_from_slice(&file_attrs);
        arm_attr.extend_from_slice(&sub);
    }

    // write the file: section headers last
    let ehsize = if is32 { 52usize } else { 64usize };
    let mut f: Vec<u8> = vec![0u8; ehsize];
    let mut sh: Vec<[u64; 10]> = Vec::new();
    let mut push_sec = |sh: &mut Vec<[u64; 10]>,
                        name: u32,
                        ty: u64,
                        flags: u64,
                        off: u64,
                        size: u64,
                        link: u32,
                        info: u32,
                        align: u64,
                        entsize: u64| {
        sh.push([name as u64, ty, flags, 0, off, size, link as u64, info as u64, align, entsize]);
    };
    push_sec(&mut sh, 0, 0, 0, 0, 0, 0, 0, 0, 0);

    let align_to = |f: &mut Vec<u8>, a: u64| {
        while (f.len() as u64) % a != 0 {
            f.push(0);
        }
    };
    let text_align = if is32 { 4u64 } else { 16u64 };

    let off_text = f.len() as u64;
    f.extend_from_slice(&bodies[0]);
    push_sec(&mut sh, n_text, 1, 6, off_text, bodies[0].len() as u64, 0, 0, text_align, 0);

    align_to(&mut f, 8);
    let off_rodata = f.len() as u64;
    f.extend_from_slice(&bodies[1]);
    push_sec(&mut sh, n_rodata, 1, 2, off_rodata, bodies[1].len() as u64, 0, 0, 8, 0);

    align_to(&mut f, 8);
    let off_data = f.len() as u64;
    f.extend_from_slice(&bodies[2]);
    push_sec(&mut sh, n_data, 1, 3, off_data, bodies[2].len() as u64, 0, 0, 8, 0);

    let off_bss = f.len() as u64;
    push_sec(&mut sh, n_bss, 8, 3, off_bss, obj.bss.len() as u64, 0, 0, 16, 0);

    align_to(&mut f, 8);
    let off_symtab = f.len() as u64;
    f.extend_from_slice(&symtab);
    push_sec(
        &mut sh,
        n_symtab,
        2,
        0,
        off_symtab,
        symtab.len() as u64,
        6,
        first_global,
        if is32 { 4 } else { 8 },
        sym_entsize as u64,
    );

    let off_strtab = f.len() as u64;
    f.extend_from_slice(&strtab);
    push_sec(&mut sh, n_strtab, 3, 0, off_strtab, strtab.len() as u64, 0, 0, 1, 0);

    let off_shstr = f.len() as u64;
    f.extend_from_slice(&shstr);
    push_sec(&mut sh, n_shstrtab, 3, 0, off_shstr, shstr.len() as u64, 0, 0, 1, 0);

    let rel_type: u64 = if is32 { 9 } else { 4 };
    let rel_entsize: u64 = if is32 { 8 } else { 24 };
    let rel_names = [n_rel_text, n_rel_rodata, n_rel_data];
    let rel_targets = [1u32, 2, 3];
    for i in 0..3 {
        align_to(&mut f, if is32 { 4 } else { 8 });
        let off = f.len() as u64;
        f.extend_from_slice(&rel[i]);
        push_sec(
            &mut sh,
            rel_names[i],
            rel_type,
            0,
            off,
            rel[i].len() as u64,
            5,
            rel_targets[i],
            if is32 { 4 } else { 8 },
            rel_entsize,
        );
    }

    let off_note = f.len() as u64;
    push_sec(&mut sh, n_note, 1, 0, off_note, 0, 0, 0, 1, 0);

    if has_tls {
        align_to(&mut f, obj.tdata_align.max(1));
        let off_tdata = f.len() as u64;
        f.extend_from_slice(&bodies[3]);
        push_sec(
            &mut sh,
            n_tdata,
            1,
            0x403,
            off_tdata,
            bodies[3].len() as u64,
            0,
            0,
            obj.tdata_align.max(1),
            0,
        );

        let off_tbss = f.len() as u64;
        push_sec(
            &mut sh,
            n_tbss,
            8,
            0x403,
            off_tbss,
            obj.tbss.len() as u64,
            0,
            0,
            obj.tbss_align.max(1),
            0,
        );

        if !rel[3].is_empty() {
            align_to(&mut f, 8);
            let off_rt = f.len() as u64;
            f.extend_from_slice(&rel[3]);
            push_sec(
                &mut sh,
                n_rela_tdata,
                rel_type,
                0,
                off_rt,
                rel[3].len() as u64,
                5,
                shn_tdata as u32,
                8,
                rel_entsize,
            );
        }
    }

    if has_arm_attr {
        align_to(&mut f, 4);
        let off_attr = f.len() as u64;
        f.extend_from_slice(&arm_attr);
        push_sec(
            &mut sh,
            n_arm_attr,
            0x7000_0003,
            0,
            off_attr,
            arm_attr.len() as u64,
            0,
            0,
            1,
            0,
        );
    }

    align_to(&mut f, if is32 { 4 } else { 8 });
    let sh_off = f.len() as u64;
    for e in sh.iter() {
        if is32 {
            f.extend_from_slice(&(e[0] as u32).to_le_bytes());
            f.extend_from_slice(&(e[1] as u32).to_le_bytes());
            f.extend_from_slice(&(e[2] as u32).to_le_bytes());
            f.extend_from_slice(&(e[3] as u32).to_le_bytes());
            f.extend_from_slice(&(e[4] as u32).to_le_bytes());
            f.extend_from_slice(&(e[5] as u32).to_le_bytes());
            f.extend_from_slice(&(e[6] as u32).to_le_bytes());
            f.extend_from_slice(&(e[7] as u32).to_le_bytes());
            f.extend_from_slice(&(e[8] as u32).to_le_bytes());
            f.extend_from_slice(&(e[9] as u32).to_le_bytes());
        } else {
            f.extend_from_slice(&(e[0] as u32).to_le_bytes());
            f.extend_from_slice(&(e[1] as u32).to_le_bytes());
            f.extend_from_slice(&e[2].to_le_bytes());
            f.extend_from_slice(&e[3].to_le_bytes());
            f.extend_from_slice(&e[4].to_le_bytes());
            f.extend_from_slice(&e[5].to_le_bytes());
            f.extend_from_slice(&(e[6] as u32).to_le_bytes());
            f.extend_from_slice(&(e[7] as u32).to_le_bytes());
            f.extend_from_slice(&e[8].to_le_bytes());
            f.extend_from_slice(&e[9].to_le_bytes());
        }
    }

    f[0..4].copy_from_slice(&[0x7F, b'E', b'L', b'F']);
    f[4] = if is32 { 1 } else { 2 };
    f[5] = 1;
    f[6] = 1;
    if is32 {
        f[16..18].copy_from_slice(&1u16.to_le_bytes());
        f[18..20].copy_from_slice(&emachine.to_le_bytes());
        f[20..24].copy_from_slice(&1u32.to_le_bytes());
        f[32..36].copy_from_slice(&(sh_off as u32).to_le_bytes());
        f[36..40].copy_from_slice(&eflags.to_le_bytes());
        f[40..42].copy_from_slice(&52u16.to_le_bytes());
        f[46..48].copy_from_slice(&40u16.to_le_bytes());
        f[48..50].copy_from_slice(&(sh.len() as u16).to_le_bytes());
        f[50..52].copy_from_slice(&7u16.to_le_bytes());
    } else {
        f[16..18].copy_from_slice(&1u16.to_le_bytes());
        f[18..20].copy_from_slice(&emachine.to_le_bytes());
        f[20..24].copy_from_slice(&1u32.to_le_bytes());
        f[40..48].copy_from_slice(&sh_off.to_le_bytes());
        f[48..52].copy_from_slice(&eflags.to_le_bytes());
        f[52..54].copy_from_slice(&64u16.to_le_bytes());
        f[58..60].copy_from_slice(&64u16.to_le_bytes());
        f[60..62].copy_from_slice(&(sh.len() as u16).to_le_bytes());
        f[62..64].copy_from_slice(&7u16.to_le_bytes());
    }

    std::fs::write(out, &f).map_err(|e| format!("cannot write '{}': {}", out, crate::io_text(&e)))?;
    let _ = rel_entries;
    Ok(())
}

// ===================== dynamic ELF64 (x86-64 System V) =====================
// Default executable on the Linux SysV target: everything the objects do not
// define is imported from the system C library through a PLT, so the binary
// carries no libc body of its own. `-static` selects the self-contained path.
//
// The loading side follows what the reference toolchain emits: PT_INTERP plus a
// PT_DYNAMIC section holding a GNU hash table (the SysV hash is not accepted by
// current glibc), a dynamic symbol table, one JUMP_SLOT relocation per import and
// a resolver stub. The bloom filter is filled with ones, which never filters out a
// lookup, so the table stays correct without duplicating x86-64 hash quirks.

fn dyn_gnu_hash(name: &str) -> u32 {
    let mut h: u32 = 5381;
    for b in name.as_bytes() {
        h = h.wrapping_mul(33).wrapping_add(*b as u32);
    }
    h
}

pub fn write_elf_dynamic(m: &Merged, entry: &str, out: &str) -> Result<(), String> {
    let base: u64 = 0x400000;
    let phnum: u64 = if m.has_tls() { 6 } else { 5 };
    let hdr_size: u64 = 64 + 56 * phnum;
    let interp: &[u8] = b"/lib64/ld-linux-x86-64.so.2\0";

    // imports: every referenced symbol the objects do not define
    let mut names: Vec<String> = Vec::new();
    let mut found: BTreeMap<String, usize> = BTreeMap::new();
    for (_, _, sym, _, _) in m.fixups.iter() {
        if m.sym(sym).is_some() || found.contains_key(sym) {
            continue;
        }
        found.insert(sym.clone(), names.len());
        names.push(sym.clone());
    }
    if !found.contains_key("__libc_start_main") {
        found.insert("__libc_start_main".to_string(), names.len());
        names.push("__libc_start_main".to_string());
    }
    let n = names.len();

    // Variables owned by the C library (stdout, errno tables, argv/environ) are
    // reached through a COPY relocation: the executable owns the storage and the
    // loader fills it at startup. Functions keep going through the PLT.
    const COPY_NAMES: [&str; 11] = [
        "stdin",
        "stdout",
        "stderr",
        "environ",
        "__environ",
        "optarg",
        "optind",
        "opterr",
        "optopt",
        "tzname",
        "timezone",
    ];
    let mut copies: Vec<(usize, u64)> = Vec::new();
    {
        let mut off = 0u64;
        for i in 0..n {
            if COPY_NAMES.contains(&names[i].as_str()) {
                copies.push((i, off));
                off += 8;
            }
        }
    }
    let copy_total = 8 * copies.len() as u64;
    let copy_of = |sym: &str| -> Option<u64> {
        for (i, off) in copies.iter() {
            if names[*i] == *sym {
                return Some(*off);
            }
        }
        None
    };

    let (msec, moff) = m
        .sym(entry)
        .ok_or_else(|| format!("entry symbol '{}' not defined", entry))?;
    if msec != SEC_TEXT {
        return Err(format!("entry symbol '{}' is not code", entry));
    }

    // Bucket order: the GNU hash chain requires all symbols of a bucket to be
    // adjacent, so the dynamic symbol order is the sorted order and the PLT slot
    // of a name is its position here.
    let hashes: Vec<u32> = names.iter().map(|s| dyn_gnu_hash(s)).collect();
    let nbucket: u32 = (n as u32).max(1);
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|a, b| {
        let ka = (hashes[*a] % nbucket, hashes[*a], names[*a].as_str());
        let kb = (hashes[*b] % nbucket, hashes[*b], names[*b].as_str());
        ka.cmp(&kb)
    });
    let mut slot = vec![0usize; n];
    for (pos, orig) in order.iter().enumerate() {
        slot[*orig] = pos;
    }
    let seq: Vec<String> = order.iter().map(|i| names[*i].clone()).collect();

    // string and dynamic symbol tables (in bucket order)
    let mut dynstr: Vec<u8> = vec![0];
    let mut name_off: Vec<u32> = Vec::with_capacity(n);
    for nm in seq.iter() {
        name_off.push(dynstr.len() as u32);
        dynstr.extend_from_slice(nm.as_bytes());
        dynstr.push(0);
    }
    let soname_off = dynstr.len() as u64;
    dynstr.extend_from_slice(b"rcc.out\0");
    let libc_name_off = dynstr.len() as u64;
    dynstr.extend_from_slice(b"libc.so.6\0");
    let libm_name_off = dynstr.len() as u64;
    dynstr.extend_from_slice(b"libm.so.6\0");

    let mut dynsym: Vec<u8> = vec![0u8; 24];

    let nn = n as u64;
    let start_off = align_up(m.text.len() as u64, 16);
    let plt_off = align_up(start_off + 33, 16);
    let plt_size = 16 * (nn + 1);
    let text_len = plt_off + plt_size;
    let text_va = base + align_up(hdr_size, 0x1000);
    let rodata_va = text_va + text_len;

    let dynstr_off = align_up(m.rodata.len() as u64, 8);
    let dynsym_off = align_up(dynstr_off + dynstr.len() as u64, 8);
    let rela_off = dynsym_off + 24 * (nn + 1);
    let jmprel_off = rela_off + 24 * copies.len() as u64;
    let ghash_off = align_up(jmprel_off + 24 * nn, 8);
    // nbuckets, symoffset, bloom_size, bloom_shift, bloom[1], buckets[n], chains[n]
    let ghash_len = 16 + 8 + 4 * nn + 4 * nn;
    let rodata_len = ghash_off + ghash_len;

    let data_va = align_up(rodata_va + rodata_len, 0x1000);
    let dyn_entries: u64 = 18; // dynpairs below plus the trailing DT_NULL
    let dyn_bytes = 16 * dyn_entries;
    let dyn_off = align_up(m.data.len() as u64, 8);
    let got_off = dyn_off + dyn_bytes;
    let data_len = got_off + 8 * (3 + nn);
    // The TLS initialisation image follows the writable data; the loader copies
    // it into each thread's block from PT_TLS.
    let tls_va = align_up(data_va + data_len, m.tls_align.max(1));
    let tls_mem = tls_va + m.tdata.len() as u64;
    let tls_end_va = tls_mem + m.tbss_len;
    let bss_va = align_up(tls_end_va, 16);
    let copy_base = align_up(bss_va + m.bss_len, 8);
    // dynamic symbols (bucket order): functions are imports, copied variables
    // point at the storage the executable owns.
    for k in 0..n {
        let c = copy_of(&seq[k]);
        dynsym.extend_from_slice(&name_off[k].to_le_bytes());
        dynsym.push(if c.is_some() { 0x11 } else { 0x12 });
        dynsym.push(0);
        dynsym.extend_from_slice(&0u16.to_le_bytes());
        dynsym.extend_from_slice(&(c.map(|o| copy_base + o).unwrap_or(0u64)).to_le_bytes());
        dynsym.extend_from_slice(&(if c.is_some() { 8u64 } else { 0u64 }).to_le_bytes());
    }
    let data_files = tls_va + m.tdata.len() as u64 - data_va;
    let data_mems = copy_base + copy_total - data_va;
    let got_va = data_va + got_off;
    let dynamic_va = data_va + dyn_off;
    let plt_va = text_va + plt_off;
    let entry_va = text_va + start_off;
    let main_va = text_va + moff;

    let stub_va = |name: &str| -> Option<u64> {
        found
            .get(name)
            .map(|orig| plt_va + 16 * (slot[*orig] as u64 + 1))
    };
    let vaddr = |sec: u8, off: u64| -> u64 {
        match sec {
            SEC_TEXT => text_va + off,
            SEC_RODATA => rodata_va + off,
            SEC_DATA => data_va + off,
            SEC_TDATA => tls_va + off,
            SEC_TBSS => tls_mem + off,
            _ => bss_va + off,
        }
    };

    let mut text = m.text.clone();
    let mut rodata = m.rodata.clone();
    let mut data = m.data.clone();
    let mut tdata = m.tdata.clone();

    for (sec, off, sym, kind, addend) in m.fixups.iter() {
        if *kind == FixKind::TpOff32 {
            let value = m
                .tpoff(sym)
                .ok_or_else(|| format!("'{}' is not a thread-local symbol", sym))?
                + addend;
            if value < i32::MIN as i64 || value > i32::MAX as i64 {
                return Err(format!("thread-local offset out of range for '{}'", sym));
            }
            let o = *off as usize;
            let buf: &mut Vec<u8> = match *sec {
                SEC_TEXT => &mut text,
                SEC_RODATA => &mut rodata,
                SEC_DATA => &mut data,
                SEC_TDATA => &mut tdata,
                _ => return Err("relocation in a zero-filled section".to_string()),
            };
            if o + 4 > buf.len() {
                return Err("relocation out of range".to_string());
            }
            buf[o..o + 4].copy_from_slice(&(value as i32).to_le_bytes());
            continue;
        }
        let s_addr = match m.sym(sym) {
            Some((ssec, soff)) => {
                if ssec == SEC_TDATA || ssec == SEC_TBSS {
                    return Err(format!(
                        "the address of the thread-local object '{}' is not a link-time constant",
                        sym
                    ));
                }
                vaddr(ssec, soff)
            }
            None if sym == "__rcc_tls_block_end" => tls_end_va,
            None => match copy_of(sym) {
                Some(off) => copy_base + off,
                None => stub_va(sym).ok_or_else(|| format!("undefined symbol '{}'", sym))?,
            },
        } as i64;
        let p_addr = vaddr(*sec, *off) as i64;
        let o = *off as usize;
        let buf: &mut Vec<u8> = match *sec {
            SEC_TEXT => &mut text,
            SEC_RODATA => &mut rodata,
            SEC_DATA => &mut data,
            SEC_TDATA => &mut tdata,
            _ => return Err("relocation in bss".to_string()),
        };
        let room = |b: &Vec<u8>, need: usize| -> bool { o + need <= b.len() };
        match kind {
            FixKind::Abs64 => {
                if !room(buf, 8) {
                    return Err("relocation out of range".to_string());
                }
                buf[o..o + 8].copy_from_slice(&((s_addr + addend) as u64).to_le_bytes());
            }
            FixKind::Abs32 => {
                if !room(buf, 4) {
                    return Err("relocation out of range".to_string());
                }
                buf[o..o + 4].copy_from_slice(&((s_addr + addend) as i32).to_le_bytes());
            }
            FixKind::Pc32 | FixKind::Plt32 => {
                let v = s_addr + addend - (p_addr + 4);
                if v < i32::MIN as i64 || v > i32::MAX as i64 {
                    return Err(format!("relocation overflow for '{}'", sym));
                }
                if !room(buf, 4) {
                    return Err("relocation out of range".to_string());
                }
                buf[o..o + 4].copy_from_slice(&(v as i32).to_le_bytes());
            }
            _ => return Err(format!("relocation kind not valid for x86-64: '{}'", sym)),
        }
    }

    // generated entry stub: hand argc/argv to __libc_start_main, then halt
    while (text.len() as u64) < start_off {
        text.push(0);
    }
    let libc_stub =
        stub_va("__libc_start_main").ok_or_else(|| "missing __libc_start_main".to_string())?;
    let mut start: Vec<u8> = vec![
        0x31, 0xED, // xor %ebp,%ebp
        0x49, 0x89, 0xD1, // mov %rdx,%r9
        0x5E, // pop %rsi
        0x48, 0x89, 0xE2, // mov %rsp,%rdx
        0x48, 0x83, 0xE4, 0xF0, // and $-16,%rsp
        0x50, // push %rax
        0x54, // push %rsp
        0x45, 0x31, 0xC0, // xor %r8d,%r8d
        0x31, 0xC9, // xor %ecx,%ecx
        0x48, 0x8D, 0x3D, 0, 0, 0, 0, // lea main(%rip),%rdi
        0xE8, 0, 0, 0, 0, // call __libc_start_main@plt
        0xF4, // hlt
    ];
    let lea_rel = main_va as i64 - (entry_va as i64 + 27);
    start[23..27].copy_from_slice(&(lea_rel as i32).to_le_bytes());
    let call_rel = libc_stub as i64 - (entry_va as i64 + 32);
    start[28..32].copy_from_slice(&(call_rel as i32).to_le_bytes());
    text.extend_from_slice(&start);

    // .plt: resolver entry plus one stub per import
    while (text.len() as u64) < plt_off {
        text.push(0);
    }
    text.push(0xFF);
    text.push(0x35);
    text.extend_from_slice(&(((got_va + 8) as i64 - (plt_va as i64 + 6)) as i32).to_le_bytes());
    text.push(0xFF);
    text.push(0x25);
    text.extend_from_slice(&(((got_va + 16) as i64 - (plt_va as i64 + 12)) as i32).to_le_bytes());
    text.extend_from_slice(&[0x0F, 0x1F, 0x40, 0x00]);
    for i in 0..nn {
        let sv = plt_va + 16 * (i + 1);
        let g = got_va + 24 + 8 * i;
        text.push(0xFF);
        text.push(0x25);
        text.extend_from_slice(&((g as i64 - (sv as i64 + 6)) as i32).to_le_bytes());
        text.push(0x68);
        text.extend_from_slice(&(i as u32).to_le_bytes());
        text.push(0xE9);
        text.extend_from_slice(&((plt_va as i64 - (sv as i64 + 16)) as i32).to_le_bytes());
    }

    // .rela.dyn: one R_X86_64_COPY entry per imported variable, so the loader
    // copies the C library object into the slot the executable owns.
    let mut rela: Vec<u8> = Vec::new();
    for (i, off) in copies.iter() {
        rela.extend_from_slice(&(copy_base + *off).to_le_bytes());
        let info: u64 = (((slot[*i] as u64) + 1) << 32) | 5;
        rela.extend_from_slice(&info.to_le_bytes());
        rela.extend_from_slice(&0u64.to_le_bytes());
    }
    // .rela.plt: one jump slot per import, symbol index = slot + 1
    for i in 0..nn {
        rela.extend_from_slice(&(got_va + 24 + 8 * i).to_le_bytes());
        let info: u64 = ((i + 1) << 32) | 7;
        rela.extend_from_slice(&info.to_le_bytes());
        rela.extend_from_slice(&0u64.to_le_bytes());
    }

    // GNU hash table: a single all-ones bloom word, buckets, then chains
    let mut ghash: Vec<u8> = Vec::new();
    ghash.extend_from_slice(&nbucket.to_le_bytes()); // nbuckets
    ghash.extend_from_slice(&1u32.to_le_bytes()); // symoffset
    ghash.extend_from_slice(&1u32.to_le_bytes()); // bloom_size
    ghash.extend_from_slice(&6u32.to_le_bytes()); // bloom_shift
    ghash.extend_from_slice(&u64::MAX.to_le_bytes()); // bloom word
    let mut buckets = vec![0u32; nbucket as usize];
    for pos in 0..n {
        let h = (hashes[order[pos]] % nbucket) as usize;
        if buckets[h] == 0 {
            buckets[h] = pos as u32 + 1;
        }
    }
    for b in buckets.iter() {
        ghash.extend_from_slice(&b.to_le_bytes());
    }
    for pos in 0..n {
        let cur = (hashes[order[pos]] % nbucket) as usize;
        let sym_idx = pos as u32 + 1;
        let end = pos + 1 >= n || (hashes[order[pos + 1]] % nbucket) as usize != cur;
        let next = if end { (sym_idx + 1) | 1 } else { sym_idx + 1 };
        ghash.extend_from_slice(&next.to_le_bytes());
    }

    let mut ro: Vec<u8> = rodata.clone();
    while (ro.len() as u64) < dynstr_off {
        ro.push(0);
    }
    ro.extend_from_slice(&dynstr);
    while (ro.len() as u64) < dynsym_off {
        ro.push(0);
    }
    ro.extend_from_slice(&dynsym);
    while (ro.len() as u64) < rela_off {
        ro.push(0);
    }
    ro.extend_from_slice(&rela);
    while (ro.len() as u64) < ghash_off {
        ro.push(0);
    }
    ro.extend_from_slice(&ghash);
    while (ro.len() as u64) < rodata_len {
        ro.push(0);
    }

    while (data.len() as u64) < dyn_off {
        data.push(0);
    }
    let dynpairs: [(u64, u64); 17] = [
        (1, libc_name_off),                    // DT_NEEDED
        (1, libm_name_off),                    // DT_NEEDED
        (0x6ffffef5, rodata_va + ghash_off),   // DT_GNU_HASH
        (5, rodata_va + dynstr_off),           // DT_STRTAB
        (6, rodata_va + dynsym_off),           // DT_SYMTAB
        (9, 24),                               // DT_RELAENT
        (10, dynstr.len() as u64),             // DT_STRSZ
        (11, 24),                              // DT_SYMENT
        (2, 24 * nn),                           // DT_PLTRELSZ
        (20, 7),                               // DT_PLTREL
        (23, rodata_va + jmprel_off),          // DT_JMPREL
        (7, rodata_va + rela_off),             // DT_RELA
        (8, 24 * (nn + copies.len() as u64)),   // DT_RELASZ
        (3, got_va),                           // DT_PLTGOT
        (30, 8),                               // DT_FLAGS = DF_BIND_NOW
        (21, 0),                               // DT_DEBUG, filled in by the loader
        (14, soname_off),                      // DT_SONAME
    ];
    for (t, v) in dynpairs.iter() {
        data.extend_from_slice(&t.to_le_bytes());
        data.extend_from_slice(&v.to_le_bytes());
    }
    data.extend_from_slice(&0u64.to_le_bytes()); // DT_NULL
    data.extend_from_slice(&0u64.to_le_bytes());
    data.extend_from_slice(&dynamic_va.to_le_bytes()); // GOT[0] = &_DYNAMIC
    data.extend_from_slice(&0u64.to_le_bytes());
    data.extend_from_slice(&0u64.to_le_bytes());
    for _ in 0..nn {
        data.extend_from_slice(&0u64.to_le_bytes());
    }

    // file image
    let mut file: Vec<u8> = Vec::new();
    let mut eh = [0u8; 64];
    eh[0..4].copy_from_slice(&[0x7F, b'E', b'L', b'F']);
    eh[4] = 2;
    eh[5] = 1;
    eh[6] = 1;
    eh[16..18].copy_from_slice(&2u16.to_le_bytes()); // ET_EXEC
    eh[18..20].copy_from_slice(&0x3Eu16.to_le_bytes());
    eh[20..24].copy_from_slice(&1u32.to_le_bytes());
    eh[24..32].copy_from_slice(&entry_va.to_le_bytes());
    eh[32..40].copy_from_slice(&64u64.to_le_bytes());
    eh[40..48].copy_from_slice(&0u64.to_le_bytes());
    eh[48..52].copy_from_slice(&0u32.to_le_bytes());
    eh[52..54].copy_from_slice(&64u16.to_le_bytes());
    eh[54..56].copy_from_slice(&56u16.to_le_bytes());
    eh[56..58].copy_from_slice(&(phnum as u16).to_le_bytes());
    eh[58..60].copy_from_slice(&0u16.to_le_bytes());
    eh[60..62].copy_from_slice(&0u16.to_le_bytes());
    eh[62..64].copy_from_slice(&0u16.to_le_bytes());
    file.extend_from_slice(&eh);

    let ph = |p_type: u32, flags: u32, off: u64, va: u64, filesz: u64, memsz: u64, al: u64| -> [u8; 56] {
        let mut b = [0u8; 56];
        b[0..4].copy_from_slice(&p_type.to_le_bytes());
        b[4..8].copy_from_slice(&flags.to_le_bytes());
        b[8..16].copy_from_slice(&off.to_le_bytes());
        b[16..24].copy_from_slice(&va.to_le_bytes());
        b[24..32].copy_from_slice(&va.to_le_bytes());
        b[32..40].copy_from_slice(&filesz.to_le_bytes());
        b[40..48].copy_from_slice(&memsz.to_le_bytes());
        b[48..56].copy_from_slice(&al.to_le_bytes());
        b
    };

    let seg1_filesz = (text_va - base) + text_len + rodata_len;
    file.extend_from_slice(&ph(6, 4, 64, base + 64, 56 * phnum, 56 * phnum, 8));
    file.extend_from_slice(&ph(1, 5, 0, base, seg1_filesz, seg1_filesz, 0x1000));
    file.extend_from_slice(&ph(1, 6, data_va - base, data_va, data_files, data_mems, 0x1000));
    file.extend_from_slice(&ph(3, 4, hdr_size, base + hdr_size, interp.len() as u64, interp.len() as u64, 1));
    file.extend_from_slice(&ph(2, 6, data_va - base + dyn_off, dynamic_va, dyn_bytes, dyn_bytes, 8));
    if m.has_tls() {
        file.extend_from_slice(&ph(
            7,
            4,
            tls_va - base,
            tls_va,
            m.tdata.len() as u64,
            m.tls_memsz(),
            m.tls_align.max(1),
        ));
    }
    file.extend_from_slice(interp);

    while (file.len() as u64) < text_va - base {
        file.push(0);
    }
    file.extend_from_slice(&text);
    file.extend_from_slice(&ro);
    while (file.len() as u64) < data_va - base {
        file.push(0);
    }
    file.extend_from_slice(&data);
    while (file.len() as u64) < tls_va - base {
        file.push(0);
    }
    file.extend_from_slice(&tdata);

    // -g: same minimal line table and section header table as the static writer.
    if !m.dbg_lines.is_empty() {
        let mut dbg = build_debug_line(text_va, &m.dbg_files, &m.dbg_lines);

        let mut shstr: Vec<u8> = vec![0];
        shstr.extend_from_slice(b".debug_line");
        shstr.push(0);
        let n_debug_line = 1u32;
        let n_shstrtab = shstr.len() as u32;
        shstr.extend_from_slice(b".shstrtab");
        shstr.push(0);

        while file.len() % 8 != 0 {
            file.push(0);
        }
        let dbg_off = file.len() as u64;
        let dbg_size = dbg.len() as u64;
        file.append(&mut dbg);

        let shstr_off = file.len() as u64;
        let shstr_size = shstr.len() as u64;
        file.extend_from_slice(&shstr);

        while file.len() % 8 != 0 {
            file.push(0);
        }
        let sh_off = file.len() as u64;

        push_shdr(&mut file, 0, 0, 0, 0, 0, 0); // NULL
        push_shdr(&mut file, n_debug_line, 1, 0, dbg_off, dbg_size, 1);
        push_shdr(&mut file, n_shstrtab, 3, 0, shstr_off, shstr_size, 1);

        file[40..48].copy_from_slice(&sh_off.to_le_bytes()); // e_shoff
        file[58..60].copy_from_slice(&64u16.to_le_bytes()); // e_shentsize
        file[60..62].copy_from_slice(&3u16.to_le_bytes()); // e_shnum
        file[62..64].copy_from_slice(&2u16.to_le_bytes()); // e_shstrndx
    }
    std::fs::write(out, &file).map_err(|e| format!("cannot write '{}': {}", out, crate::io_text(&e)))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(out, std::fs::Permissions::from_mode(0o755));
    }
    Ok(())
}

/// COFF relocatable object for the x86-64 Windows target.
pub fn write_rel_coff(obj: &Object, out: &str) -> Result<(), String> {
    write_rel_coff_for(obj, false, out)
}

/// COFF relocatable object for the 32-bit Windows target.  Every symbol gets
/// the C decoration (a leading underscore) the i386 ABI expects.
pub fn write_rel_coff32(obj: &Object, out: &str) -> Result<(), String> {
    write_rel_coff_for(obj, true, out)
}

fn write_rel_coff_for(obj: &Object, is32: bool, out: &str) -> Result<(), String> {
    if !obj.tdata.is_empty() || !obj.tbss.is_empty() {
        return Err("thread-local storage is not supported in COFF objects".to_string());
    }
    let machine: u16 = if is32 { 0x014c } else { 0x8664 };
    let (ch_text, ch_rdata, ch_data, ch_bss): (u32, u32, u32, u32) = if is32 {
        (0x6000_0020, 0x4000_0040, 0xc000_0040, 0xc000_0080)
    } else {
        (0x6050_0020, 0x4050_0040, 0xc050_0040, 0xc050_0080)
    };
    let (rel32, addr64, addr32): (u16, u16, u16) = if is32 {
        (0x0014, 0x0000, 0x0006)
    } else {
        (0x0004, 0x0001, 0x0002)
    };

    fn coff_name8(name: &str, strtab: &mut Vec<u8>) -> [u8; 8] {
        let mut n = [0u8; 8];
        if name.len() <= 8 {
            n[..name.len()].copy_from_slice(name.as_bytes());
        } else {
            let off = strtab.len() as u32 + 4;
            strtab.extend_from_slice(name.as_bytes());
            strtab.push(0);
            let s = format!("/{}", off);
            n[..s.len()].copy_from_slice(s.as_bytes());
        }
        n
    }

    fn shnum(plan: &[(u8, &'static str, u32, Vec<u8>, u32)], sec: u8) -> i16 {
        plan.iter()
            .position(|p| p.0 == sec)
            .map(|i| i as i16 + 1)
            .unwrap_or(0)
    }

    let all: [(u8, &'static str, u32, Vec<u8>, u32); 4] = [
        (SEC_TEXT, ".text", ch_text, obj.text.clone(), 0),
        (SEC_RODATA, ".rdata", ch_rdata, obj.rodata.clone(), 0),
        (SEC_DATA, ".data", ch_data, obj.data.clone(), 0),
        (SEC_BSS, ".bss", ch_bss, Vec::new(), obj.bss.len() as u32),
    ];
    let mut plan: Vec<(u8, &'static str, u32, Vec<u8>, u32)> = Vec::new();
    for (sec, name, ch, body, size) in all.into_iter() {
        let sz = if sec == SEC_BSS { size } else { body.len() as u32 };
        let used = sec == SEC_TEXT
            || sz > 0
            || obj.labels.values().any(|(s, _)| *s == sec)
            || obj.fixups.iter().any(|f| f.sec == sec);
        if !used {
            continue;
        }
        plan.push((sec, name, ch, body, sz));
    }
    if plan.is_empty() {
        return Err("nothing to write into the object file".to_string());
    }

    let mut strtab: Vec<u8> = Vec::new();
    let mut entries: Vec<[u8; 18]> = Vec::new();
    let mut idx: BTreeMap<String, u32> = BTreeMap::new();
    let mut relocs: Vec<Vec<(u32, u32, u16)>> = vec![Vec::new(); plan.len()];

    // one section symbol per section, each carrying a section definition record
    for (i, (sec, name, _ch, _body, size)) in plan.iter().enumerate() {
        let nrel = obj
            .fixups
            .iter()
            .filter(|f| f.sec == *sec && f.kind != FixKind::TpOff32)
            .count() as u16;
        let mut e = [0u8; 18];
        e[..8].copy_from_slice(&coff_name8(name, &mut strtab));
        e[12..14].copy_from_slice(&((i as i16) + 1).to_le_bytes());
        e[16] = 3;
        e[17] = 1;
        entries.push(e);
        let mut aux = [0u8; 18];
        aux[0..4].copy_from_slice(&size.to_le_bytes());
        aux[4..6].copy_from_slice(&nrel.to_le_bytes());
        aux[12..14].copy_from_slice(&((i as i16) + 1).to_le_bytes());
        entries.push(aux);
    }

    let mut locals: Vec<(&String, u8, u64)> = Vec::new();
    let mut globals: Vec<(&String, u8, u64)> = Vec::new();
    for (name, (sec, off)) in obj.labels.iter() {
        if obj.globals.contains(name) {
            globals.push((name, *sec, *off));
        } else {
            locals.push((name, *sec, *off));
        }
    }
    let mut undef: Vec<&String> = obj
        .fixups
        .iter()
        .filter(|f| !obj.labels.contains_key(&f.sym))
        .map(|f| &f.sym)
        .collect();
    undef.sort();
    undef.dedup();

    let decorate = |name: &str| -> String {
        if is32 && !name.starts_with('.') {
            format!("_{}", name)
        } else {
            name.to_string()
        }
    };

    for (name, sec, off) in locals.iter().chain(globals.iter()) {
        let class = if obj.globals.contains(*name) { 2 } else { 3 };
        let ty = if *sec == SEC_TEXT { 0x20u16 } else { 0 };
        let at = entries.len() as u32;
        let mut e = [0u8; 18];
        e[..8].copy_from_slice(&coff_name8(&decorate(name), &mut strtab));
        e[8..12].copy_from_slice(&(*off as u32).to_le_bytes());
        e[12..14].copy_from_slice(&shnum(&plan, *sec).to_le_bytes());
        e[14..16].copy_from_slice(&ty.to_le_bytes());
        e[16] = class;
        entries.push(e);
        idx.insert((*name).clone(), at);
    }
    for name in undef.iter() {
        let at = entries.len() as u32;
        let mut e = [0u8; 18];
        e[..8].copy_from_slice(&coff_name8(&decorate(name), &mut strtab));
        e[16] = 2;
        entries.push(e);
        idx.insert((*name).clone(), at);
    }

    for f in obj.fixups.iter() {
        let si = match idx.get(&f.sym) {
            Some(v) => *v,
            None => return Err(format!("internal: missing symbol '{}'", f.sym)),
        };
        let ty = match f.kind {
            FixKind::Pc32 | FixKind::Plt32 => rel32,
            FixKind::Abs64 => {
                if is32 {
                    return Err(format!(
                        "64-bit relocation for '{}' cannot go into a 32-bit COFF object",
                        f.sym
                    ));
                }
                addr64
            }
            FixKind::Abs32 => addr32,
            _ => {
                return Err(format!(
                    "relocation for '{}' is not supported in a COFF object",
                    f.sym
                ))
            }
        };
        let slot = match plan.iter().position(|p| p.0 == f.sec) {
            Some(i) => i,
            None => return Err("relocation in a section that cannot hold one".to_string()),
        };
        // COFF keeps the addend in the field itself; a REL32 counts from the end
        // of the four-byte field, which is exactly how the fixup addend is defined
        let buf: &mut Vec<u8> = &mut plan[slot].3;
        let o = f.off as usize;
        if ty == addr64 && !is32 {
            if o + 8 > buf.len() {
                return Err("reloc out of range".to_string());
            }
            buf[o..o + 8].copy_from_slice(&f.addend.to_le_bytes());
        } else {
            let v = match i32::try_from(f.addend) {
                Ok(v) => v,
                Err(_) => return Err("reloc addend out of range".to_string()),
            };
            if o + 4 > buf.len() {
                return Err("reloc out of range".to_string());
            }
            buf[o..o + 4].copy_from_slice(&v.to_le_bytes());
        }
        relocs[slot].push((f.off as u32, si, ty));
    }

    let pad4 = |f: &mut Vec<u8>| {
        while f.len() % 4 != 0 {
            f.push(0);
        }
    };

    let mut file: Vec<u8> = vec![0u8; 20 + 40 * plan.len()];
    let mut raw_off = vec![0u32; plan.len()];
    for i in 0..plan.len() {
        if plan[i].0 == SEC_BSS {
            continue;
        }
        pad4(&mut file);
        raw_off[i] = file.len() as u32;
        let body = plan[i].3.clone();
        file.extend_from_slice(&body);
    }
    let mut rel_off = vec![0u32; plan.len()];
    for i in 0..plan.len() {
        if relocs[i].is_empty() {
            continue;
        }
        pad4(&mut file);
        rel_off[i] = file.len() as u32;
        relocs[i].sort_by_key(|r| r.0);
        for (va, si, ty) in relocs[i].iter() {
            file.extend_from_slice(&va.to_le_bytes());
            file.extend_from_slice(&si.to_le_bytes());
            file.extend_from_slice(&ty.to_le_bytes());
        }
    }
    pad4(&mut file);
    let ptr_sym = file.len() as u32;
    let nsym = entries.len() as u32;
    for e in entries.iter() {
        file.extend_from_slice(e);
    }
    let strtab_len = strtab.len() as u32 + 4;
    file.extend_from_slice(&strtab_len.to_le_bytes());
    file.extend_from_slice(&strtab);

    file[0..2].copy_from_slice(&machine.to_le_bytes());
    file[2..4].copy_from_slice(&(plan.len() as u16).to_le_bytes());
    file[4..8].copy_from_slice(&0u32.to_le_bytes());
    file[8..12].copy_from_slice(&ptr_sym.to_le_bytes());
    file[12..16].copy_from_slice(&nsym.to_le_bytes());
    file[16..18].copy_from_slice(&0u16.to_le_bytes());
    file[18..20].copy_from_slice(&0u16.to_le_bytes());

    for (i, (sec, name, ch, _body, size)) in plan.iter().enumerate() {
        let base = 20 + i * 40;
        let mut nm = [0u8; 8];
        let n = name.len().min(8);
        nm[..n].copy_from_slice(&name.as_bytes()[..n]);
        file[base..base + 8].copy_from_slice(&nm);
        file[base + 8..base + 12].copy_from_slice(&0u32.to_le_bytes());
        file[base + 12..base + 16].copy_from_slice(&0u32.to_le_bytes());
        file[base + 16..base + 20].copy_from_slice(&size.to_le_bytes());
        let praw = if *sec == SEC_BSS { 0 } else { raw_off[i] };
        file[base + 20..base + 24].copy_from_slice(&praw.to_le_bytes());
        file[base + 24..base + 28].copy_from_slice(&rel_off[i].to_le_bytes());
        file[base + 28..base + 32].copy_from_slice(&0u32.to_le_bytes());
        file[base + 32..base + 34].copy_from_slice(&(relocs[i].len() as u16).to_le_bytes());
        file[base + 34..base + 36].copy_from_slice(&0u16.to_le_bytes());
        file[base + 36..base + 40].copy_from_slice(&ch.to_le_bytes());
    }

    std::fs::write(out, &file).map_err(|e| format!("cannot write '{}': {}", out, crate::io_text(&e)))?;
    Ok(())
}

/// Read a relocatable ELF object back into the in-memory form the linker uses,
/// so `rcc a.o` works without an external linker.  The machine checker returns
/// the target the object was built for.
pub fn read_rel_elf(path: &str) -> Result<(Object, crate::codegen::Abi), String> {
    use crate::codegen::Abi;
    let data = std::fs::read(path).map_err(|e| format!("cannot read '{}': {}", path, crate::io_text(&e)))?;
    if data.len() < 52 || &data[0..4] != b"\x7fELF" {
        return Err(format!("'{}' is not an ELF object", path));
    }
    let is32 = data[4] == 1;
    if data[5] != 1 {
        return Err(format!("'{}' is not a little-endian object", path));
    }
    let rd16 = |o: usize| -> u16 { u16::from_le_bytes([data[o], data[o + 1]]) };
    let rd32 = |o: usize| -> u32 {
        u32::from_le_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]])
    };
    let rd64 = |o: usize| -> u64 {
        let mut b = [0u8; 8];
        b.copy_from_slice(&data[o..o + 8]);
        u64::from_le_bytes(b)
    };
    let etype = rd16(16);
    if etype != 1 {
        return Err(format!("'{}' is not a relocatable object", path));
    }
    let emachine = rd16(18);
    let abi = match (emachine, is32) {
        (62, false) => Abi::SysV,
        (183, false) => Abi::A64,
        (3, true) => Abi::I386,
        (40, true) => Abi::Arm7,
        _ => return Err(format!("'{}' has an unsupported machine type", path)),
    };
    let (shoff, shentsize, shnum, shstrndx) = if is32 {
        (rd32(32) as usize, rd16(46) as usize, rd16(48) as usize, rd16(50) as usize)
    } else {
        (rd64(40) as usize, rd16(58) as usize, rd16(60) as usize, rd16(62) as usize)
    };
    if shnum == 0 || shoff == 0 {
        return Err(format!("'{}' has no section table", path));
    }

    struct Sh {
        name: String,
        ty: u32,
        off: usize,
        size: usize,
        link: usize,
        info: usize,
        align: u64,
        entsize: usize,
    }
    let mut shdrs: Vec<Sh> = Vec::new();
    for i in 0..shnum {
        let b = shoff + i * shentsize;
        let (name_off, ty, off, size, link, info, align, entsize) = if is32 {
            (
                rd32(b) as usize,
                rd32(b + 4),
                rd32(b + 16) as usize,
                rd32(b + 20) as usize,
                rd32(b + 24) as usize,
                rd32(b + 28) as usize,
                rd32(b + 32) as u64,
                rd32(b + 36) as usize,
            )
        } else {
            (
                rd32(b) as usize,
                rd32(b + 4),
                rd64(b + 24) as usize,
                rd64(b + 32) as usize,
                rd32(b + 40) as usize,
                rd32(b + 44) as usize,
                rd64(b + 48),
                rd64(b + 56) as usize,
            )
        };
        shdrs.push(Sh { name: String::new(), ty, off, size, link, info, align, entsize });
        let _ = name_off;
    }
    // section names come from the section name table
    let names_off = shdrs[shstrndx].off;
    let names_size = shdrs[shstrndx].size;
    let cstr = |base: usize, off: usize| -> String {
        let mut s = Vec::new();
        let mut i = base + off;
        while i < base + names_size && i < data.len() && data[i] != 0 {
            s.push(data[i]);
            i += 1;
        }
        String::from_utf8_lossy(&s).to_string()
    };
    for i in 0..shnum {
        let b = shoff + i * shentsize;
        let no = rd32(b) as usize;
        shdrs[i].name = cstr(names_off, no);
    }

    let find = |n: &str| -> Option<usize> {
        shdrs.iter().position(|s| s.name == n && s.ty != 8)
    };
    let find_bss = || -> Option<usize> {
        shdrs.iter().position(|s| s.name == ".bss")
    };
    let sec_bytes = |i: usize| -> Vec<u8> {
        if i >= data.len() {
            return Vec::new();
        }
        data[shdrs[i].off..(shdrs[i].off + shdrs[i].size).min(data.len())].to_vec()
    };

    let mut obj = Object::default();
    let mut sec_of_shndx: BTreeMap<usize, u8> = BTreeMap::new();
    if let Some(i) = find(".text") {
        obj.text = sec_bytes(i);
        sec_of_shndx.insert(i, SEC_TEXT);
    }
    if let Some(i) = find(".rodata") {
        obj.rodata = sec_bytes(i);
        sec_of_shndx.insert(i, SEC_RODATA);
    }
    if let Some(i) = find(".data") {
        obj.data = sec_bytes(i);
        sec_of_shndx.insert(i, SEC_DATA);
    }
    if let Some(i) = find_bss() {
        obj.bss = vec![0u8; shdrs[i].size];
        sec_of_shndx.insert(i, SEC_BSS);
    }
    if let Some(i) = find(".tdata") {
        obj.tdata = sec_bytes(i);
        obj.tdata_align = shdrs[i].align;
        sec_of_shndx.insert(i, SEC_TDATA);
    }
    if let Some(i) = find(".tbss") {
        obj.tbss = vec![0u8; shdrs[i].size];
        obj.tbss_align = shdrs[i].align;
        sec_of_shndx.insert(i, SEC_TBSS);
    }

    // symbols
    let symtab = find(".symtab").ok_or_else(|| format!("'{}' has no symbol table", path))?;
    let strtab = shdrs[symtab].link;
    let str_off = shdrs[strtab].off;
    let str_size = shdrs[strtab].size;
    let str_at = |o: usize| -> String {
        let mut s = Vec::new();
        let mut i = str_off + o;
        while i < str_off + str_size && i < data.len() && data[i] != 0 {
            s.push(data[i]);
            i += 1;
        }
        String::from_utf8_lossy(&s).to_string()
    };
    let sym_entsize = if is32 { 16 } else { 24 };
    let count = shdrs[symtab].size / sym_entsize;
    let mut sym_names: Vec<String> = Vec::new();
    for i in 0..count {
        let b = shdrs[symtab].off + i * sym_entsize;
        let (name_off, value, info, shndx) = if is32 {
            (rd32(b) as usize, rd32(b + 4) as u64, data[b + 12], rd16(b + 14) as usize)
        } else {
            (rd32(b) as usize, rd64(b + 8), data[b + 4], rd16(b + 6) as usize)
        };
        let name = str_at(name_off);
        sym_names.push(name.clone());
        let bind = info >> 4;
        let stype = info & 0xf;
        if shndx == 0 || stype == 3 || stype == 4 || name.is_empty() {
            // undefined, section symbol or file symbol: not a label
            continue;
        }
        if let Some(sec) = sec_of_shndx.get(&shndx) {
            obj.labels.insert(name.clone(), (*sec, value));
            if bind == 1 || bind == 2 {
                obj.globals.insert(name);
            }
        }
    }

    // relocations
    let kind_of = |ty: u32| -> Option<FixKind> {
        match (abi, ty) {
            (Abi::SysV, 1) => Some(FixKind::Abs64),
            (Abi::SysV, 2) => Some(FixKind::Pc32),
            (Abi::SysV, 4) => Some(FixKind::Plt32),
            (Abi::SysV, 10) => Some(FixKind::Abs32),
            (Abi::SysV, 23) => Some(FixKind::TpOff32),
            (Abi::A64, 257) => Some(FixKind::Abs64),
            (Abi::A64, 275) => Some(FixKind::A64AdrpHi21),
            (Abi::A64, 277) => Some(FixKind::A64AddLo12),
            (Abi::A64, 283) => Some(FixKind::A64Call26),
            (Abi::I386, 1) => Some(FixKind::Abs32),
            (Abi::I386, 2) => Some(FixKind::Pc32),
            (Abi::Arm7, 2) => Some(FixKind::Abs32),
            (Abi::Arm7, 28) => Some(FixKind::ArmCall24),
            (Abi::Arm7, 43) => Some(FixKind::ArmAddr16),
            _ => None,
        }
    };
    for (i, s) in shdrs.iter().enumerate() {
        if s.ty != 4 && s.ty != 9 {
            continue;
        }
        let target = match sec_of_shndx.get(&s.info) {
            Some(v) => *v,
            None => continue,
        };
        let rela = s.ty == 4;
        let esz = if rela { if is32 { 12 } else { 24 } } else { 8 };
        let n = s.size / esz;
        for k in 0..n {
            let b = s.off + k * esz;
            let (off, sym, ty, addend) = if rela {
                if is32 {
                    (rd32(b) as u64, rd32(b + 4) >> 8, rd32(b + 4) & 0xff, rd32(b + 8) as i32 as i64)
                } else {
                    let info = rd64(b + 8);
                    (rd64(b) , (info >> 32) as u32, (info & 0xffff_ffff) as u32, rd64(b + 16) as i64)
                }
            } else {
                let info = rd32(b + 4);
                // a REL entry keeps its addend in the relocated field itself
                let field = shdrs[s.info].off + rd32(b) as usize;
                let a = if field + 4 <= data.len() {
                    rd32(field) as i32 as i64
                } else {
                    0
                };
                (rd32(b) as u64, info >> 8, info & 0xff, a)
            };
            let name = match sym_names.get(sym as usize) {
                Some(n) if !n.is_empty() => n.clone(),
                _ => continue,
            };
            if abi == Abi::Arm7 && ty == 44 {
                continue;
            }
            let kind = match kind_of(ty) {
                Some(k) => k,
                None => return Err(format!("relocation type {} in '{}' is not supported", ty, path)),
            };
            // the in-memory addend is relative to the field start, the ELF one to
            // the end of the field for PC-relative kinds; ARM keeps its addend in
            // the instruction bits, so those fields are never touched
            let addend = match kind {
                FixKind::ArmCall24 | FixKind::ArmAddr16 => 0,
                FixKind::Pc32 | FixKind::Plt32 if !rela => addend + 4,
                FixKind::Pc32 | FixKind::Plt32 => addend + 4,
                _ => addend,
            };
            obj.fixups.push(Fixup { sec: target, off, sym: name, kind, addend });
            let _ = i;
        }
    }

    Ok((obj, abi))
}

/// Which target a relocatable ELF object was built for.
pub fn object_abi(path: &str) -> Result<crate::codegen::Abi, String> {
    let (_, abi) = read_rel_elf(path)?;
    Ok(abi)
}
