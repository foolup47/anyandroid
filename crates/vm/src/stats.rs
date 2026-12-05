//! Static bytecode statistics: which opcodes real apps use, to order interpreter work.
use anyandroid_dex::Dex;

/// Length in 16-bit code units of the instruction at `pc` (handles data payload pseudo-instructions).
pub fn insn_units(insns: &[u16], pc: usize) -> usize {
    let w = insns[pc];
    let op = (w & 0xff) as u8;
    if op == 0 && w != 0 {
        return match w {
            0x0100 => insns.get(pc + 1).map_or(1, |&s| s as usize * 2 + 4),
            0x0200 => insns.get(pc + 1).map_or(1, |&s| s as usize * 4 + 2),
            0x0300 => {
                let width = insns.get(pc + 1).copied().unwrap_or(0) as usize;
                let size = insns.get(pc + 2).copied().unwrap_or(0) as usize
                    | (insns.get(pc + 3).copied().unwrap_or(0) as usize) << 16;
                (size.saturating_mul(width)).div_ceil(2) + 4
            }
            _ => 1,
        };
    }
    match op {
        0x02
        | 0x05
        | 0x08
        | 0x13
        | 0x15
        | 0x16
        | 0x19
        | 0x1a
        | 0x1c
        | 0x1f
        | 0x20
        | 0x22
        | 0x23
        | 0x29
        | 0x2d..=0x3d
        | 0x44..=0x6d
        | 0x90..=0xaf
        | 0xd0..=0xe2
        | 0xfe
        | 0xff => 2,
        0x03
        | 0x06
        | 0x09
        | 0x14
        | 0x17
        | 0x1b
        | 0x24..=0x26
        | 0x2a..=0x2c
        | 0x6e..=0x72
        | 0x74..=0x78
        | 0xfc
        | 0xfd => 3,
        0xfa | 0xfb => 4,
        0x18 => 5,
        _ => 1,
    }
}

#[derive(Debug)]
pub struct Histogram {
    pub methods_with_code: usize,
    pub instructions: u64,
    /// opcode -> (instruction count, number of methods containing it)
    pub per_opcode: [(u64, u64); 256],
}

impl Default for Histogram {
    fn default() -> Self {
        Self::new()
    }
}

impl Histogram {
    pub fn new() -> Self {
        Histogram {
            methods_with_code: 0,
            instructions: 0,
            per_opcode: [(0, 0); 256],
        }
    }
    pub fn add_dex(&mut self, dex: &Dex) {
        for def in 0..dex.class_defs.len() {
            let Ok(cd) = dex.class_data(def) else {
                continue;
            };
            for m in cd.direct_methods.iter().chain(cd.virtual_methods.iter()) {
                let Some(code) = &m.code else { continue };
                self.methods_with_code += 1;
                let mut seen = [false; 256];
                let mut pc = 0;
                while pc < code.insns.len() {
                    let w = code.insns[pc];
                    let n = insn_units(&code.insns, pc);
                    if !(w & 0xff == 0 && w != 0) {
                        let op = (w & 0xff) as usize;
                        self.per_opcode[op].0 += 1;
                        if !seen[op] {
                            seen[op] = true;
                            self.per_opcode[op].1 += 1;
                        }
                        self.instructions += 1;
                    }
                    pc += n.max(1);
                }
            }
        }
    }
}

/// Counts (invoke-custom + invoke-custom/range, invoke-polymorphic + /range) instructions in a DEX.
/// invoke-custom is what d8 leaves in the DEX for lambdas / string concatenation when minSdk >= 26;
/// AnyAndroid does not run it yet.
pub fn count_dynamic_invokes(dex: &anyandroid_dex::Dex) -> (u64, u64) {
    let (mut custom, mut poly) = (0u64, 0u64);
    for def in 0..dex.class_defs.len() {
        let Ok(cd) = dex.class_data(def) else {
            continue;
        };
        for m in cd.direct_methods.iter().chain(cd.virtual_methods.iter()) {
            let Some(code) = &m.code else { continue };
            let insns = &code.insns;
            let mut pc = 0usize;
            while pc < insns.len() {
                match (insns[pc] & 0xff) as u8 {
                    0xfc | 0xfd => custom += 1,
                    0xfa | 0xfb => poly += 1,
                    _ => {}
                }
                pc += insn_units(insns, pc);
            }
        }
    }
    (custom, poly)
}
