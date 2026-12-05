use crate::VmError;

pub const MAX_OBJECTS: usize = 1 << 20;

#[derive(Debug, Clone)]
pub enum Obj {
    Str(Vec<u16>),
    Builder(Vec<u16>),
    Instance {
        class: String,
        fields: Vec<u32>,
    },
    PrintStream {
        err: bool,
    },
    /// Array of 32-bit-or-smaller elements. `desc` is the array type, e.g. `[I`, `[Ljava/lang/String;`.
    Array {
        desc: String,
        data: Vec<u32>,
    },
    /// Array of long/double elements.
    WideArray {
        desc: String,
        data: Vec<u64>,
    },
    /// A built-in `java.lang.Throwable` family object (message and cause are handles, 0 = null).
    Throwable {
        class: String,
        msg: u32,
        cause: u32,
    },
    /// Integer, Long, Boolean, Character (and friends) boxes. `class` is the type descriptor.
    Boxed {
        class: String,
        v: u64,
    },
    /// A `java.lang.Class` object.
    ClassRef(String),
}

#[derive(Debug)]
enum Slot {
    Free,
    Live(Obj, bool),
}

/// Handle heap. Index 0 is reserved for null. Objects never move, so handles stay valid.
#[derive(Debug)]
pub struct Heap {
    slots: Vec<Slot>,
    free: Vec<u32>,
}

impl Default for Heap {
    fn default() -> Self {
        Self::new()
    }
}

impl Heap {
    pub fn new() -> Heap {
        Heap {
            slots: vec![Slot::Free],
            free: vec![],
        }
    }

    pub fn alloc(&mut self, o: Obj) -> Result<u32, VmError> {
        if let Some(h) = self.free.pop() {
            self.slots[h as usize] = Slot::Live(o, false);
            return Ok(h);
        }
        if self.slots.len() >= MAX_OBJECTS {
            return Err(VmError::OutOfMemory);
        }
        self.slots.push(Slot::Live(o, false));
        Ok((self.slots.len() - 1) as u32)
    }

    pub fn get(&self, h: u32) -> Result<&Obj, VmError> {
        match self.slots.get(h as usize) {
            Some(Slot::Live(o, _)) if h != 0 => Ok(o),
            _ if h == 0 => Err(VmError::NullPointer),
            _ => Err(VmError::BadHandle(h)),
        }
    }

    pub fn get_mut(&mut self, h: u32) -> Result<&mut Obj, VmError> {
        match self.slots.get_mut(h as usize) {
            Some(Slot::Live(o, _)) if h != 0 => Ok(o),
            _ if h == 0 => Err(VmError::NullPointer),
            _ => Err(VmError::BadHandle(h)),
        }
    }

    pub fn is_live(&self, v: u32) -> bool {
        v != 0 && matches!(self.slots.get(v as usize), Some(Slot::Live(..)))
    }

    pub fn live_count(&self) -> usize {
        self.slots
            .iter()
            .filter(|s| matches!(s, Slot::Live(..)))
            .count()
    }

    /// Mark and sweep. `roots` are raw words; any word equal to a live handle counts as a reference.
    /// Returns the number of objects freed.
    pub fn collect(&mut self, roots: &[u32]) -> usize {
        let mut work: Vec<u32> = vec![];
        for &r in roots {
            self.mark(r, &mut work);
        }
        while let Some(h) = work.pop() {
            let fields: Vec<u32> = match &self.slots[h as usize] {
                Slot::Live(Obj::Instance { fields, .. }, _) => fields.clone(),
                Slot::Live(Obj::Array { desc, data }, _)
                    if desc.starts_with("[L") || desc.starts_with("[[") =>
                {
                    data.clone()
                }
                Slot::Live(Obj::Throwable { msg, cause, .. }, _) => vec![*msg, *cause],
                _ => continue,
            };
            for f in fields {
                self.mark(f, &mut work);
            }
        }
        let mut freed = 0;
        for i in 1..self.slots.len() {
            match &mut self.slots[i] {
                Slot::Live(_, m) if *m => *m = false,
                Slot::Live(..) => {
                    self.slots[i] = Slot::Free;
                    self.free.push(i as u32);
                    freed += 1;
                }
                Slot::Free => {}
            }
        }
        freed
    }

    fn mark(&mut self, v: u32, work: &mut Vec<u32>) {
        if v == 0 {
            return;
        }
        if let Some(Slot::Live(_, m)) = self.slots.get_mut(v as usize) {
            if !*m {
                *m = true;
                work.push(v);
            }
        }
    }
}
