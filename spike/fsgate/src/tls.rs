//! The thread-local storage block arithmetic, kept apart from the platform so it can be tested anywhere.
//!
//! x86_64 Android and Linux use TLS variant II: the thread pointer sits at the end of the block and a
//! variable at `st_value` inside the block is reached at `%fs:(st_value - memsz)`, a negative offset.
//! That is the whole of what the gate's arithmetic has to get right, and getting it wrong is not a
//! crash: the guest reads a plausible value from the wrong place, which is why it is tested.

/// Where one object's TLS image goes and how big the block has to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    /// PT_TLS p_memsz: the size of the image including the zero-filled tail.
    pub memsz: u64,
    /// PT_TLS p_align.
    pub align: u64,
}

impl Layout {
    /// Bytes to allocate for one thread's block. The thread pointer goes at the block's end, so the
    /// block has to be a whole number of alignments and at least as large as the image.
    pub fn block_size(&self) -> u64 {
        let align = if self.align == 0 { 16 } else { self.align };
        let units = (self.memsz + align - 1) / align;
        (units.max(1)) * align
    }

    /// The offset a symbol at `st_value` inside the image sits from the thread pointer, which is
    /// negative or zero: the block ends at the thread pointer.
    pub fn tpoff(&self, st_value: u64) -> i64 {
        st_value as i64 - self.block_size() as i64
    }

    /// Where the image's byte `at` lands inside a block that starts at `base`, given the thread pointer
    /// is `base + block_size()`.
    pub fn address_of(&self, base: u64, at: u64) -> u64 {
        base + self.block_size() - self.memsz + at
    }
}

#[cfg(test)]
mod tests {
    use super::Layout;

    #[test]
    fn the_thread_pointer_sits_at_the_end_of_the_block() {
        let layout = Layout { memsz: 8, align: 8 };
        assert_eq!(layout.block_size(), 8);
        assert_eq!(layout.tpoff(0), -8);
        assert_eq!(layout.tpoff(4), -4);
        assert_eq!(layout.address_of(0x1000, 4), 0x1004);
    }

    #[test]
    fn the_block_is_rounded_up_to_the_alignment() {
        let layout = Layout { memsz: 5, align: 16 };
        assert_eq!(layout.block_size(), 16);
        assert_eq!(layout.tpoff(0), -16);
        assert_eq!(layout.address_of(0x1000, 0), 0x1000 + 16 - 5);
    }

    #[test]
    fn an_empty_image_still_gets_a_block() {
        let layout = Layout { memsz: 0, align: 0 };
        assert_eq!(layout.block_size(), 16);
        assert_eq!(layout.tpoff(0), -16);
    }
}
