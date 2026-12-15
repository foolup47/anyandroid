//! A Windows `UNWIND_INFO` header translated into the CFI rows a DWARF walker reads.
//!
//! On Windows a frame is described by `.pdata` and `UNWIND_INFO`, and a System V unwinder reads neither. This module is
//! the first half of the bridge: it takes the bytes of one `UNWIND_INFO` header, applies the same validation the
//! `.pdata` reader applies, and produces the row list a CIE and FDE would carry - the CFA rule, the advance to each
//! code's offset, and the register or stack rule that code states.
//!
//! What it does not do: it does not emit DWARF bytes, it does not register anything with the unwinder, and it does not
//! handle an epilog or a chained entry. Those are named in `untranslated` rather than guessed at, so the list of
//! operations still to implement is the module's output and not a reader's surprise (docs/DECISIONS.md entry 442).

/// One row of the CFI program a translated header produces.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Rule {
    /// The canonical frame address is this register plus this offset, in bytes.
    DefCfa { register: u8, offset: u32 },
    /// This register is saved at the CFA minus this many bytes.
    Offset { register: u8, saved_at: u32 },
    /// The prologue's position has advanced to this byte.
    AdvanceLoc { delta: u8 },
}

/// A translated header: the CIE's constants, and the rows the FDE's program carries.
#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Translated {
    /// Bytes per code unit; always 1 on x86_64.
    pub code_align: u8,
    /// The factor DWARF multiplies an `Offset` by; -8 on x86_64.
    pub data_align: i8,
    /// The register the return address is in: `RIP` is 16 in DWARF's x86_64 numbering.
    pub return_register: u8,
    /// The prologue length the header states.
    pub prolog: u8,
    /// The rows, in the order the codes state them.
    pub rules: Vec<Rule>,
    /// `(operation, info)` for every code this module does not translate, so an unimplemented operation is a list.
    pub untranslated: Vec<(u8, u8)>,
}

/// The DWARF number for `rsp`, which is what the CFA is relative to before the frame pointer is set.
const RSP: u8 = 7;
/// The DWARF number for `rip`, the return address.
const RIP: u8 = 16;
/// DWARF's x86_64 numbering for `rax` is 0 and for `r15` is 15, so a `UNWIND_INFO` register number is the DWARF
/// number for every nonvolatile register Windows can name.
fn dwarf_register(register: u8) -> u8 {
    register
}

/// Read a little-endian `u16`, or `None` when it runs past the bytes given.
fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    let two = bytes.get(at..at + 2)?;
    Some(u16::from_le_bytes([two[0], two[1]]))
}

/// Read a little-endian `u32`, or `None` when it runs past the bytes given.
fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    let four = bytes.get(at..at + 4)?;
    Some(u32::from_le_bytes([four[0], four[1], four[2], four[3]]))
}

/// Translate one `UNWIND_INFO` header, given its own bytes starting at the version byte.
///
/// The refusals are the `.pdata` reader's refusals, in this module's own words: a version that is not 1 or 2, a code
/// array that runs past the bytes given, an allocation that does not fit inside the prologue, and offsets that do not
/// descend.
pub fn translate(bytes: &[u8]) -> Result<Translated, String> {
    let first = *bytes.first().ok_or("the header is empty")?;
    let version = first & 0x7;
    let prolog = *bytes.get(1).ok_or("the header has no prologue byte")?;
    let count = *bytes.get(2).ok_or("the header has no code count")?;
    let frame = *bytes.get(3).ok_or("the header has no frame byte")?;
    let frame_register = frame & 0xf;
    let frame_offset = frame >> 4;
    if version != 1 && version != 2 {
        return Err(format!("unwind version {version} is not 1 or 2"));
    }
    if bytes.len() < 4 + usize::from(count) * 2 {
        return Err(format!(
            "{count} unwind code(s) run past the end of the header"
        ));
    }
    let mut rules = Vec::new();
    let mut untranslated = Vec::new();
    let mut previous: Option<u8> = None;
    let mut code = 0usize;
    while code < usize::from(count) {
        let raw = u16_at(bytes, 4 + code * 2).ok_or("a code runs past the end of the header")?;
        let offset = (raw & 0xff) as u8;
        let operation = ((raw >> 8) & 0xf) as u8;
        let info = ((raw >> 12) & 0xf) as u8;
        if let Some(previous) = previous {
            if offset >= previous {
                return Err(format!(
                    "unwind code offsets are not in descending order (offset {offset} after {previous})"
                ));
            }
        }
        previous = Some(offset);
        if offset > prolog {
            return Err(format!(
                "the code at offset {offset} lies past the prologue's {prolog} byte(s)"
            ));
        }
        rules.push(Rule::AdvanceLoc { delta: offset });
        match operation {
            // UWOP_PUSH_NONVOL: the register is pushed, so the CFA is one more slot above rsp.
            0x0 => {
                let pushed = rules
                    .iter()
                    .filter(|rule| matches!(rule, Rule::Offset { .. }))
                    .count() as u32;
                rules.push(Rule::Offset {
                    register: dwarf_register(info),
                    saved_at: 8 + pushed * 8,
                });
            }
            // The position rule, for every code and not only the allocating ones: a code's offset is a position inside
            // the prologue, so it cannot be past the prologue's length (docs/DECISIONS.md entry 444). The first form of
            // this rule added the allocation to the offset, which refuses ordinary frames such as `sub rsp,0x18` at
            // offset 4 in a 4-byte prologue.
            // UWOP_ALLOC_LARGE: the stack pointer moves, and the CFA does not, so no rule is emitted; the slot count is
            // consumed here so the next code is read from the right place.
            0x1 => {
                let extra = if info == 0 {
                    let near = u16_at(bytes, 4 + (code + 1) * 2)
                        .ok_or("an allocation runs past the end of the header")?;
                    code += 1;
                    u32::from(near) * 8
                } else if info == 1 {
                    let far = u32_at(bytes, 4 + (code + 1) * 2)
                        .ok_or("an allocation runs past the end of the header")?;
                    code += 2;
                    far
                } else {
                    untranslated.push((operation, info));
                    code += 1;
                    continue;
                };
                let _ = extra;
            }
            // UWOP_ALLOC_SMALL: the same, with the size in the info nibble.
            0x2 => {
                let _ = info;
            }
            // UWOP_SET_FPREG: from here the CFA is the frame register plus the header's frame offset, scaled by 16.
            0x3 => rules.push(Rule::DefCfa {
                register: dwarf_register(frame_register),
                offset: u32::from(frame_offset) * 16,
            }),
            // UWOP_SAVE_NONVOL: the register is saved at the stack slot the next code names.
            0x4 => {
                let slot = u16_at(bytes, 4 + (code + 1) * 2)
                    .ok_or("a saved register runs past the header")?;
                rules.push(Rule::Offset {
                    register: dwarf_register(info),
                    saved_at: u32::from(slot) * 8,
                });
                code += 1;
            }
            // UWOP_SAVE_XMM128: the next slot is the offset in 16-byte units, and the register is an XMM register, which
            // DWARF numbers from 17 on x86_64. This is the one refused operation the probe's own table uses - 16 slots
            // (docs/DECISIONS.md entry 444).
            0x8 => {
                let slot = u16_at(bytes, 4 + (code + 1) * 2)
                    .ok_or("a saved XMM register runs past the header")?;
                rules.push(Rule::Offset {
                    register: 17 + info,
                    saved_at: u32::from(slot) * 16,
                });
                code += 1;
            }
            // Everything else - far saves, epilogs, machine frames, chained entries - is named, not guessed.
            _ => {
                untranslated.push((operation, info));
                // Its slots are still consumed, because the array's count covers every slot and reading a data slot as
                // a code would invent rules no prologue contains.
                code += match operation {
                    0x5 | 0x9 => 2,
                    0x6 => 1,
                    _ => 0,
                };
            }
        }
        code += 1;
    }
    // The CFA before any code runs: rsp plus 8, which is the return address a call pushed.
    rules.insert(
        0,
        Rule::DefCfa {
            register: RSP,
            offset: 8,
        },
    );
    Ok(Translated {
        code_align: 1,
        data_align: -8,
        return_register: RIP,
        prolog,
        rules,
        untranslated,
    })
}

/// A CIE and an FDE as bytes: what a DWARF walker is handed for one function.
#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Encoded {
    pub cie: Vec<u8>,
    pub fde: Vec<u8>,
}

/// DWARF's CIE version this module emits.
const CIE_VERSION: u8 = 1;
/// `CFA_DEF_CFA`.
const CFA_DEF_CFA: u8 = 0x0c;
/// `CFA_OFFSET`, with the register in the low six bits.
const CFA_OFFSET: u8 = 0x80;
/// `CFA_ADVANCE_LOC`, with the delta in the low six bits.
const CFA_ADVANCE_LOC: u8 = 0x40;
/// `CFA_NOP`, the padding instruction.
const CFA_NOP: u8 = 0x00;

fn uleb(out: &mut Vec<u8>, mut value: u64) {
    loop {
        let mut byte = (value & 0x7f) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if value == 0 {
            return;
        }
    }
}

fn sleb(out: &mut Vec<u8>, mut value: i64) {
    loop {
        let byte = (value & 0x7f) as u8;
        value >>= 7;
        let done = (value == 0 && byte & 0x40 == 0) || (value == -1 && byte & 0x40 != 0);
        out.push(if done { byte } else { byte | 0x80 });
        if done {
            return;
        }
    }
}

/// Pad a section to a four-byte boundary with `CFA_NOP`, which every reader ignores.
fn pad(out: &mut Vec<u8>) {
    while !out.len().is_multiple_of(4) {
        out.push(CFA_NOP);
    }
}

impl Translated {
    /// The CIE and FDE for one function, at `initial_location` and `address_range`.
    ///
    /// A header that names an operation this module does not translate is refused here rather than emitted as a frame
    /// that unwinds wrongly: a frame with a missing rule looks like a frame with no saves, which a walker believes
    /// (docs/DECISIONS.md entry 450).
    pub fn encode(&self, initial_location: u64, address_range: u64) -> Result<Encoded, String> {
        if let Some((operation, info)) = self.untranslated.first() {
            return Err(format!(
                "operation {operation:#x} (info {info:#x}) has no DWARF rule, so this frame is not emitted"
            ));
        }
        let mut cie = Vec::new();
        cie.extend_from_slice(&[0, 0, 0, 0]); // length, filled in below
        cie.extend_from_slice(&[0, 0, 0, 0]); // CIE id
        cie.push(CIE_VERSION);
        cie.push(0); // augmentation: none
        uleb(&mut cie, u64::from(self.code_align));
        sleb(&mut cie, i64::from(self.data_align));
        cie.push(self.return_register);
        // The initial instructions: the CFA is rsp plus 8 before any code runs.
        for rule in &self.rules {
            if let Rule::DefCfa { register, offset } = rule {
                cie.push(CFA_DEF_CFA);
                uleb(&mut cie, u64::from(*register));
                uleb(&mut cie, u64::from(*offset));
                break;
            }
        }
        pad(&mut cie);
        let cie_length = (cie.len() - 4) as u32;
        cie[0..4].copy_from_slice(&cie_length.to_le_bytes());

        let mut fde = Vec::new();
        fde.extend_from_slice(&[0, 0, 0, 0]); // length, filled in below
        fde.extend_from_slice(&[0, 0, 0, 0]); // CIE pointer, zero means the CIE above
        fde.extend_from_slice(&initial_location.to_le_bytes());
        fde.extend_from_slice(&address_range.to_le_bytes());
        // The CIE's initial rule is already in the CIE, so the FDE carries only what changes after it.
        let mut first_def_cfa_seen = false;
        for rule in &self.rules {
            match rule {
                Rule::DefCfa { register, offset } => {
                    if !first_def_cfa_seen {
                        first_def_cfa_seen = true;
                        continue;
                    }
                    fde.push(CFA_DEF_CFA);
                    uleb(&mut fde, u64::from(*register));
                    uleb(&mut fde, u64::from(*offset));
                }
                Rule::AdvanceLoc { delta } => {
                    if *delta < 0x40 {
                        fde.push(CFA_ADVANCE_LOC | *delta);
                    } else {
                        return Err(format!(
                            "an advance of {delta} does not fit one instruction"
                        ));
                    }
                }
                Rule::Offset { register, saved_at } => {
                    fde.push(CFA_OFFSET | (register & 0x3f));
                    let factored = i64::from(*saved_at) / i64::from(-self.data_align);
                    uleb(&mut fde, factored.max(0) as u64);
                }
            }
        }
        pad(&mut fde);
        let fde_length = (fde.len() - 4) as u32;
        fde[0..4].copy_from_slice(&fde_length.to_le_bytes());
        Ok(Encoded { cie, fde })
    }
}

/// Read back the rows an [`Encoded`] CIE and FDE carry, so a test compares what was emitted rather than trusting it.
///
/// This is a reader for the bytes this module writes and no more: it understands the four instructions `encode` emits
/// and refuses anything else by name, so a change to the encoder that the reader does not follow fails the test instead
/// of passing quietly.
pub fn parse_back_header(encoded: &Encoded) -> Result<(u8, i8, u8), String> {
    let cie = &encoded.cie;
    if cie.len() < 9 {
        return Err("the CIE is shorter than its own header".into());
    }
    let version = cie[8];
    if version != CIE_VERSION {
        return Err(format!("the CIE version is {version}, not {CIE_VERSION}"));
    }
    let mut at = 10usize;
    let code_align = read_uleb(cie, &mut at)? as u8;
    let data_align = read_sleb(cie, &mut at)? as i8;
    let return_register = *cie
        .get(at)
        .ok_or("the CIE ends before its return register")?;
    Ok((code_align, data_align, return_register))
}

pub fn parse_back(encoded: &Encoded) -> Result<Vec<Rule>, String> {
    let cie = &encoded.cie;
    if cie.len() < 9 {
        return Err("the CIE is shorter than its own header".into());
    }
    let version = cie[8];
    if version != CIE_VERSION {
        return Err(format!("the CIE version is {version}, not {CIE_VERSION}"));
    }
    let mut at = 10usize;
    let code_align = read_uleb(cie, &mut at)? as u8;
    let data_align = read_sleb(cie, &mut at)? as i8;
    let return_register = cie[at];
    at += 1;
    let mut rules = Vec::new();
    let mut defined_cfa = false;
    while at < cie.len() {
        let instruction = cie[at];
        at += 1;
        if instruction == CFA_NOP {
            continue;
        }
        if instruction == CFA_DEF_CFA {
            let register = read_uleb(cie, &mut at)? as u8;
            let offset = read_uleb(cie, &mut at)? as u32;
            rules.push(Rule::DefCfa { register, offset });
            defined_cfa = true;
            continue;
        }
        return Err(format!(
            "the CIE carries an instruction {instruction:#x} this reader does not know"
        ));
    }
    if !defined_cfa {
        return Err("the CIE carries no CFA rule".into());
    }
    let fde = &encoded.fde;
    // The FDE header is the length, the CIE pointer, the initial location and the address range: 24 bytes.
    if fde.len() < 24 {
        return Err("the FDE is shorter than its own header".into());
    }
    let mut at = 24usize;
    while at < fde.len() {
        let instruction = fde[at];
        at += 1;
        match instruction {
            CFA_NOP => continue,
            CFA_DEF_CFA => {
                let register = read_uleb(fde, &mut at)? as u8;
                let offset = read_uleb(fde, &mut at)? as u32;
                rules.push(Rule::DefCfa { register, offset });
            }
            CFA_OFFSET..=0xbf => {
                let register = instruction & 0x3f;
                let factored = read_uleb(fde, &mut at)?;
                rules.push(Rule::Offset {
                    register,
                    saved_at: (factored as i64 * -i64::from(data_align)) as u32,
                });
            }
            0x40..=0x7f => rules.push(Rule::AdvanceLoc {
                delta: instruction & 0x3f,
            }),
            other => {
                return Err(format!(
                    "the FDE carries an instruction {other:#x} this reader does not know"
                ))
            }
        }
    }
    let _ = (code_align, return_register);
    Ok(rules)
}

fn read_sleb(bytes: &[u8], at: &mut usize) -> Result<i64, String> {
    let mut value = 0i64;
    let mut shift = 0u32;
    loop {
        let byte = *bytes.get(*at).ok_or("a SLEB128 value runs past the end")?;
        *at += 1;
        value |= i64::from(byte & 0x7f) << shift;
        shift += 7;
        if byte & 0x80 == 0 {
            if shift < 64 && byte & 0x40 != 0 {
                value |= -1i64 << shift;
            }
            return Ok(value);
        }
        if shift > 63 {
            return Err("a SLEB128 value is longer than 64 bits".into());
        }
    }
}

fn read_uleb(bytes: &[u8], at: &mut usize) -> Result<u64, String> {
    let mut value = 0u64;
    let mut shift = 0u32;
    loop {
        let byte = *bytes.get(*at).ok_or("a ULEB128 value runs past the end")?;
        *at += 1;
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Ok(value);
        }
        shift += 7;
        if shift > 63 {
            return Err("a ULEB128 value is longer than 64 bits".into());
        }
    }
}

/// Registering an emitted table with the DWARF unwinder, so the frames this module describes are found by the walker
/// that actually unwinds rather than by this module's own reader (docs/DECISIONS.md entry 452).
#[cfg(unix)]
pub mod register {
    use super::Encoded;

    #[repr(C)]
    pub struct FrameInfo {
        object: [u8; 64],
    }

    static mut OBJECT: FrameInfo = FrameInfo { object: [0; 64] };

    extern "C" {
        fn __register_frame_info(begin: *const u8, object: *mut FrameInfo);
        fn _Unwind_Find_FDE(pc: *const u8, bases: *mut Bases) -> *const u8;
    }

    #[repr(C)]
    #[derive(Default)]
    pub struct Bases {
        pub tbase: *const u8,
        pub tsize: usize,
        pub dbase: *const u8,
        pub dsize: usize,
        pub func: *const u8,
    }

    /// Lay an emitted CIE and FDE out as a `.eh_frame` and register it.
    ///
    /// The FDE's CIE pointer is the distance back to the CIE, which `encode` leaves zero because it does not know where
    /// the two will be placed; it is written here. The buffer is leaked on purpose: the unwinder keeps the pointer, and a
    /// freed table is a walk that reads whatever took its place.
    pub fn install(encoded: &Encoded) -> Result<(&'static [u8], usize), String> {
        let (table, fde) = table(encoded);
        unsafe {
            __register_frame_info(table.as_ptr(), std::ptr::addr_of_mut!(OBJECT));
        }
        Ok((table, fde))
    }

    /// The same table, laid out and not registered, for a caller that registers it somewhere else: a guest that carries
    /// its own unwinder has its own `__register_frame_info`, and a table registered with the host's would be invisible to
    /// the walker that runs (docs/DECISIONS.md entry 459).
    pub fn table(encoded: &Encoded) -> (&'static [u8], usize) {
        let mut bytes = Vec::with_capacity(encoded.cie.len() + encoded.fde.len());
        bytes.extend_from_slice(&encoded.cie);
        let fde_start = bytes.len();
        bytes.extend_from_slice(&encoded.fde);
        // The CIE pointer is measured from the field itself, so from fde_start + 4 back to the CIE's start.
        let pointer = (fde_start + 4) as u32;
        bytes[fde_start + 4..fde_start + 8].copy_from_slice(&pointer.to_le_bytes());
        // The table ends with a zero-length entry. A walker reads FDEs until it meets one, so a table that stops at its
        // last FDE leaves it reading whatever follows in memory: the first form of this function had no terminator, and a
        // registered run read past the end of it (docs/DECISIONS.md entry 459).
        bytes.extend_from_slice(&[0, 0, 0, 0]);
        let table: &'static [u8] = Box::leak(bytes.into_boxed_slice());
        (table, table.as_ptr() as usize + fde_start)
    }

    /// The FDE the unwinder finds for this address, or `None`.
    pub fn find(pc: usize) -> Option<usize> {
        let mut bases = Bases::default();
        let found = unsafe { _Unwind_Find_FDE(pc as *const u8, &mut bases) };
        if found.is_null() {
            None
        } else {
            Some(found as usize)
        }
    }
}
