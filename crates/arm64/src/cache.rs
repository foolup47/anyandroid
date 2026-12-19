//! A translated-block cache keyed on the guest program counter and the interpreter's own generation counters.
//!
//! The rule it implements is the one the translator's specification fixes (docs/DECISIONS.md entry 618): a block is keyed
//! on its program counter together with the generation of every 128-byte granule it covers, and a block whose granules'
//! generations have moved is discarded rather than reused. The generations are the interpreter's - `Machine` builds one
//! counter per granule and its store path bumps them - so there is one mechanism for "this code changed" and not two.
//!
//! Why it is a separate type with its own tests: the cache is the part of a translator whose mistakes are silent. A stale
//! block does not crash, it produces the answer the code used to give, which is why b2's self-modifying fixture is the case
//! that proves this and why the invalidation is checked here before any translation exists to use it.
use std::collections::HashMap;

/// The granule the interpreter's generation counters are per, in bytes. Kept equal to the interpreter's own constant by a
/// test rather than by a comment.
pub const GRANULE: u64 = 128;

struct Entry<B> {
    block: B,
    /// The granules this block covers and the generation each had when the block was made.
    key: Vec<(u64, u64)>,
}

/// Counts that make a cache's behaviour visible in a log rather than inferable from a timing.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Counts {
    pub hits: u64,
    pub misses: u64,
    pub stale: u64,
    pub built: u64,
}

pub struct BlockCache<B> {
    blocks: HashMap<u64, Entry<B>>,
    counts: Counts,
}

impl<B> Default for BlockCache<B> {
    fn default() -> Self {
        Self::new()
    }
}

impl<B> BlockCache<B> {
    pub fn new() -> Self {
        BlockCache {
            blocks: HashMap::new(),
            counts: Counts::default(),
        }
    }

    pub fn counts(&self) -> Counts {
        self.counts
    }

    /// The block at `pc`, built if it is absent or stale.
    ///
    /// `len` is the block's length in bytes, which is what decides how many granules its key covers; `generation` reads a
    /// granule's current counter from the interpreter. A block is stale when any granule it covers has a different
    /// generation from the one recorded when it was built, and stale counts are printed by the row that uses this so a
    /// self-modifying case shows its invalidation rather than merely passing.
    pub fn get_or_build<G, M>(&mut self, pc: u64, len: usize, generation: G, build: M) -> &B
    where
        G: Fn(u64) -> u64,
        M: FnOnce() -> B,
    {
        let key = key_for(pc, len, &generation);
        if let Some(entry) = self.blocks.get(&pc) {
            if entry.key == key {
                self.counts.hits += 1;
                return &self.blocks.get(&pc).expect("just looked up").block;
            }
            self.counts.stale += 1;
        } else {
            self.counts.misses += 1;
        }
        let block = build();
        self.counts.built += 1;
        self.blocks.insert(pc, Entry { block, key });
        &self.blocks.get(&pc).expect("just inserted").block
    }

    /// The same lookup, for a builder that can fail. A failed build is not cached: an error is a property of the words
    /// at that pc, and caching a placeholder for it would turn a refusal into a block that runs.
    pub fn get_or_try_build<G, M, E>(
        &mut self,
        pc: u64,
        len: usize,
        generation: G,
        build: M,
    ) -> Result<&B, E>
    where
        G: Fn(u64) -> u64,
        M: FnOnce() -> Result<B, E>,
    {
        let key = key_for(pc, len, &generation);
        if let Some(entry) = self.blocks.get(&pc) {
            if entry.key == key {
                self.counts.hits += 1;
                return Ok(&self.blocks.get(&pc).expect("just looked up").block);
            }
            self.counts.stale += 1;
        } else {
            self.counts.misses += 1;
        }
        let block = build()?;
        self.counts.built += 1;
        self.blocks.insert(pc, Entry { block, key });
        Ok(&self.blocks.get(&pc).expect("just inserted").block)
    }

    /// How many blocks are held, and how many are stale against the generations as they are now.
    pub fn audit<G: Fn(u64) -> u64>(&self, generation: G) -> (usize, usize) {
        let mut stale = 0;
        for entry in self.blocks.values() {
            if entry
                .key
                .iter()
                .any(|(granule, recorded)| generation(*granule) != *recorded)
            {
                stale += 1;
            }
        }
        (self.blocks.len(), stale)
    }
}

fn key_for<G: Fn(u64) -> u64>(pc: u64, len: usize, generation: &G) -> Vec<(u64, u64)> {
    let first = pc / GRANULE;
    let last = (pc + len.max(1) as u64 - 1) / GRANULE;
    (first..=last)
        .map(|granule| (granule * GRANULE, generation(granule * GRANULE)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(len: usize) -> Vec<u64> {
        vec![0; len.div_ceil(GRANULE as usize) + 1]
    }

    #[test]
    fn the_granule_matches_the_interpreters_own() {
        assert_eq!(GRANULE, crate::GRANULE);
    }

    #[test]
    fn a_block_is_reused_while_its_granules_are_unchanged() {
        let generations = table(4096);
        let mut cache: BlockCache<u32> = BlockCache::new();
        let read = |addr: u64| generations[(addr / GRANULE) as usize];
        let first = *cache.get_or_build(0x400, 16, read, || 7);
        let second = *cache.get_or_build(0x400, 16, read, || 9);
        assert_eq!(first, 7);
        assert_eq!(second, 7, "the cached block must be reused, not rebuilt");
        assert_eq!(cache.counts().hits, 1);
        assert_eq!(cache.counts().built, 1);
    }

    #[test]
    fn a_write_inside_the_block_makes_it_stale() {
        let mut generations = table(4096);
        let mut cache: BlockCache<u32> = BlockCache::new();
        let first = *cache.get_or_build(0x400, 16, |a| generations[(a / GRANULE) as usize], || 7);
        generations[0x400 / GRANULE as usize] += 1;
        let second = *cache.get_or_build(0x400, 16, |a| generations[(a / GRANULE) as usize], || 9);
        assert_eq!(first, 7);
        assert_eq!(second, 9, "a bumped generation must rebuild the block");
        assert_eq!(cache.counts().stale, 1);
        assert_eq!(cache.counts().built, 2);
    }

    #[test]
    fn a_write_outside_the_block_does_not_touch_it() {
        let mut generations = table(8192);
        let mut cache: BlockCache<u32> = BlockCache::new();
        let _ = cache.get_or_build(0x400, 16, |a| generations[(a / GRANULE) as usize], || 7);
        generations[0x2000 / GRANULE as usize] += 1;
        let again = *cache.get_or_build(0x400, 16, |a| generations[(a / GRANULE) as usize], || 9);
        assert_eq!(again, 7);
        assert_eq!(cache.counts().stale, 0);
    }

    #[test]
    fn a_block_that_spans_two_granules_is_invalidated_by_either() {
        let mut generations = table(4096);
        let mut cache: BlockCache<u32> = BlockCache::new();
        // A block starting 8 bytes before the granule boundary covers two granules.
        let pc = GRANULE - 8;
        let _ = cache.get_or_build(pc, 32, |a| generations[(a / GRANULE) as usize], || 7);
        generations[1] += 1;
        let rebuilt = *cache.get_or_build(pc, 32, |a| generations[(a / GRANULE) as usize], || 9);
        assert_eq!(rebuilt, 9);
        assert_eq!(cache.counts().stale, 1);
    }

    #[test]
    fn the_audit_names_a_block_the_generations_have_moved_under() {
        let mut generations = table(4096);
        let mut cache: BlockCache<u32> = BlockCache::new();
        let _ = cache.get_or_build(0x400, 16, |a| generations[(a / GRANULE) as usize], || 7);
        assert_eq!(cache.audit(|a| generations[(a / GRANULE) as usize]), (1, 0));
        generations[0x400 / GRANULE as usize] += 1;
        assert_eq!(cache.audit(|a| generations[(a / GRANULE) as usize]), (1, 1));
    }
}
