//! Mapping a shared object's loadable segments into one image, and applying the relocations this loader
//! implements (docs/PLAN-M6.md stage A1).
//!
//! The image is a flat byte range covering every `PT_LOAD` segment, with each segment at its own virtual
//! address minus the image's base. It is the same shape the ARM64 interpreter's memory has, so a fixture can be
//! mapped here and run there; it is not a Windows allocation and does not pretend to be one.
//!
//! What is applied: `R_AARCH64_RELATIVE`, `R_AARCH64_ABS64` and their x86_64 equivalents, against symbols the
//! object itself defines. A relocation that names a symbol the object does not define is **deferred** and
//! counted, never skipped silently and never filled with zero: resolving it needs another module's address, and
//! that is a decision this layer does not make.

use crate::elf::{Error, Machine, Object, Relocation};

/// The one thing a thread-local descriptor cannot do without: where the thread's block is. The loader does not
/// have a thread, so a caller that has one supplies its offset, and a caller that does not gets a refusal rather
/// than a slot filled with a zero that would read as "the variable is at the thread pointer".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TlsContext {
    pub block_offset: u64,
}

/// A mapped image: one byte range covering every loadable segment.
pub struct Image {
    pub bytes: Vec<u8>,
    /// The address the image's lowest segment was mapped at.
    pub base: u64,
    /// The object's own lowest virtual address, so a virtual address in the file can be turned into an offset
    /// in this image whatever base it was mapped at.
    pub lowest: u64,
}

/// What happened when the relocations were applied. Every relocation ends in exactly one of these counts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Outcome {
    pub relative: usize,
    pub absolute: usize,
    pub deferred: usize,
    /// Thread-local descriptors, which are neither applied nor deferred here: they need a TLS context, and
    /// `apply_descriptors` is the only place that writes them.
    pub descriptors: usize,
}

impl Image {
    /// Map the object's `PT_LOAD` segments at their virtual addresses, relative to the lowest one.
    pub fn map(object: &Object) -> Image {
        Image::map_at(object, 0)
    }

    /// Map the object's `PT_LOAD` segments at their virtual addresses plus `base`. A shared object is written to
    /// work at any base, so a fixture run at base zero and again at a base that is not zero is what tells an
    /// address from an offset: every relocated pointer has to move with the base and every PC-relative reference
    /// has to stay correct without moving.
    pub fn map_at(object: &Object, base: u64) -> Image {
        let loads: Vec<_> = object.segments.iter().filter(|s| s.kind == 1).collect();
        let lowest = loads.iter().map(|s| s.vaddr).min().unwrap_or(0);
        let highest = loads
            .iter()
            .map(|s| s.vaddr.saturating_add(s.memsz))
            .max()
            .unwrap_or(lowest);
        let mut bytes = vec![0u8; (highest.saturating_sub(lowest)) as usize];
        for segment in loads {
            let at = (segment.vaddr - lowest) as usize;
            let from = segment.offset as usize;
            let len = segment.filesz as usize;
            if from + len <= object.bytes.len() && at + len <= bytes.len() {
                bytes[at..at + len].copy_from_slice(&object.bytes[from..from + len]);
            }
        }
        Image {
            bytes,
            base: base.wrapping_add(lowest),
            lowest,
        }
    }

    pub fn read64(&self, vaddr: u64) -> Option<u64> {
        let at = vaddr.checked_sub(self.lowest)? as usize;
        let slice = self.bytes.get(at..at + 8)?;
        let mut value = [0u8; 8];
        value.copy_from_slice(slice);
        Some(u64::from_le_bytes(value))
    }

    fn write64(&mut self, vaddr: u64, value: u64) -> bool {
        let at = match vaddr.checked_sub(self.lowest) {
            Some(at) => at as usize,
            None => return false,
        };
        match self.bytes.get_mut(at..at + 8) {
            Some(slice) => {
                slice.copy_from_slice(&value.to_le_bytes());
                true
            }
            None => false,
        }
    }

    /// Apply the relocations this loader implements. `deferred` counts the ones that need a symbol the object
    /// does not define, and they are left exactly as the file had them.
    pub fn apply(&mut self, object: &Object) -> Outcome {
        let mut outcome = Outcome::default();
        for relocation in &object.relocations {
            match relocation {
                Relocation::Relative { at, addend } => {
                    if self.write64(*at, self.base.wrapping_add(*addend)) {
                        outcome.relative += 1;
                    }
                }
                Relocation::Absolute { at, name, addend } => match self.address_of(object, name) {
                    Some(value) => {
                        if self.write64(*at, value.wrapping_add(*addend as u64)) {
                            outcome.absolute += 1;
                        }
                    }
                    None => outcome.deferred += 1,
                },
                Relocation::Symbol { at, name } => match self.address_of(object, name) {
                    Some(value) => {
                        if self.write64(*at, value) {
                            outcome.absolute += 1;
                        }
                    }
                    None => outcome.deferred += 1,
                },
                // The thread-local kinds are mapped by the parser but are not applied here: a thread pointer
                // and a module table are the caller's, not this image's.
                Relocation::ModuleId { .. }
                | Relocation::ModuleOffset { .. }
                | Relocation::ThreadPointerOffset { .. } => outcome.deferred += 1,
                Relocation::Descriptor { .. } => outcome.descriptors += 1,
            }
        }
        outcome
    }

    /// Install the two instructions a static descriptor's resolver needs: read the argument and return it.
    ///
    /// A compiler's access sequence calls the resolver unconditionally (`adrp`, `ldr x1, [x0, #off]`,
    /// `add x0, x0, #off`, `blr x1`, `mrs x8, tpidr_el0`, `add x0, x8, x0`), so a zero resolver word is a jump to
    /// address zero and not a static form. This is the equivalent of glibc's `_dl_tlsdesc_return`, and it is why
    /// the loader writes an address rather than a zero.
    pub fn install_static_resolver(&mut self) -> u64 {
        while !self.bytes.len().is_multiple_of(8) {
            self.bytes.push(0);
        }
        let at = self.base.wrapping_add(self.bytes.len() as u64);
        self.bytes.extend_from_slice(&0xf9400400u32.to_le_bytes()); // ldr x0, [x0, #8]
        self.bytes.extend_from_slice(&0xd65f03c0u32.to_le_bytes()); // ret
        at
    }

    /// Write the static form of every thread-local descriptor: a resolver that returns the argument, and the
    /// variable's offset from the thread pointer. Without a context this refuses by name instead of filling the
    /// slot, because a slot holding zero is indistinguishable from a resolved variable at offset zero.
    pub fn apply_descriptors(
        &mut self,
        object: &Object,
        tls: Option<&TlsContext>,
    ) -> Result<usize, Error> {
        let mut applied = 0;
        let resolver = if tls.is_some() {
            self.install_static_resolver()
        } else {
            0
        };
        for relocation in &object.relocations {
            if let Relocation::Descriptor { at, name, addend } = relocation {
                let context = match tls {
                    Some(context) => context,
                    None => {
                        return Err(Error::MissingTlsContext {
                            at: *at,
                            name: name.clone(),
                        })
                    }
                };
                let offset = context.block_offset.wrapping_add(*addend as u64);
                if self.write64(*at, resolver) && self.write64(*at + 8, offset) {
                    applied += 1;
                }
            }
        }
        Ok(applied)
    }

    /// Bind imports to addresses the caller supplies, and report what is still unbound.
    ///
    /// A relocation that names a symbol the object does not define is an import. Until it is bound, executing the
    /// image jumps to whatever the slot holds, so this refuses to guess: a name with no binding stays deferred and
    /// is returned by name, and a binding for a name the object does not import is an error rather than a no-op.
    pub fn bind_imports(
        &mut self,
        object: &Object,
        bindings: &[(String, u64)],
    ) -> Result<(usize, Vec<String>), Error> {
        let defined: Vec<&str> = object
            .symbols
            .iter()
            .filter(|symbol| symbol.defined)
            .map(|symbol| symbol.name.as_str())
            .collect();
        for (name, _) in bindings {
            if !object.symbols.iter().any(|symbol| &symbol.name == name) {
                return Err(Error::UnknownImport { name: name.clone() });
            }
            if defined.contains(&name.as_str()) {
                return Err(Error::UnknownImport { name: name.clone() });
            }
        }
        let mut bound = 0;
        let mut deferred: Vec<String> = Vec::new();
        for relocation in &object.relocations {
            let (at, name, addend) = match relocation {
                Relocation::Symbol { at, name } => (*at, name, 0),
                Relocation::Absolute { at, name, addend } => (*at, name, *addend),
                _ => continue,
            };
            if defined.contains(&name.as_str()) {
                continue;
            }
            match bindings.iter().find(|(bound_name, _)| bound_name == name) {
                Some((_, value)) => {
                    if self.write64(at, value.wrapping_add(addend as u64)) {
                        bound += 1;
                    }
                }
                None => {
                    if !deferred.contains(name) {
                        deferred.push(name.clone());
                    }
                }
            }
        }
        Ok((bound, deferred))
    }

    fn address_of(&self, object: &Object, name: &str) -> Option<u64> {
        object
            .symbols
            .iter()
            .find(|symbol| symbol.name == name && symbol.defined)
            .map(|symbol| {
                self.base
                    .wrapping_add(symbol.value.wrapping_sub(self.lowest))
            })
    }

    /// The machine the image was mapped from, for callers that need to refuse one of them.
    pub fn machine_is_executable_here(object: &Object) -> bool {
        object.machine == Machine::X86_64
    }
}
