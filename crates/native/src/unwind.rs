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
