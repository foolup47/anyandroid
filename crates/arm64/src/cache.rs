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

/// How many times a build is retried when the generation moved while it was being built. Small on purpose: the loop is
/// there to make a torn build impossible to install, not to wait out a guest that writes code in a loop.
const BUILD_ATTEMPTS: usize = 3;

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
    /// A refusal served from the cache, so the builder was not asked again about the same word.
    pub refused: u64,
    /// A refusal recorded, which is the first time the builder refused at that address.
    pub refusal_recorded: u64,
    /// A refusal whose granules were unchanged but whose word was not: the cache was keyed on an address that no longer
    /// holds the word it refused, so the builder is asked again and the event is counted rather than hidden.
    pub refusal_stale: u64,
    /// A block whose build was thrown away because the generation moved while it was being built, which is the
    /// validate-after-build rule (docs/DECISIONS.md entry 663).
    pub rebuilt: u64,
}

pub struct BlockCache<B, E = ()> {
    blocks: HashMap<u64, Entry<B>>,
    /// Refusals, so a word the builder does not cover is not re-decided on every visit. The interpreter's own story is
    /// that a refusal was not cached and the same unsupported word was asked about again on every iteration - 78552 misses
    /// against 32 blocks built (docs/DECISIONS.md entry 604). The key is the same granule key a block carries, and the word
    /// is recorded beside it: a cache that refuses by address alone would keep refusing a word that had been rewritten
    /// under it, which is the one failure mode this cache adds to the translator (entry 640).
    refusals: HashMap<u64, Refusal<E>>,
    counts: Counts,
}

struct Refusal<E> {
    key: Vec<(u64, u64)>,
    word: u32,
    error: E,
}

impl<B, E> Default for BlockCache<B, E> {
    fn default() -> Self {
        Self::new()
    }
}

impl<B, E> BlockCache<B, E> {
    pub fn new() -> Self {
        BlockCache {
            blocks: HashMap::new(),
            refusals: HashMap::new(),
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
    pub fn get_or_try_build<G, M>(
        &mut self,
        pc: u64,
        len: usize,
        generation: G,
        word: u32,
        build: M,
    ) -> Result<&B, E>
    where
        G: Fn(u64) -> u64,
        M: FnMut() -> Result<B, E>,
        E: Clone,
    {
        let key = key_for(pc, len, &generation);
        if let Some(entry) = self.blocks.get(&pc) {
            if entry.key == key {
                self.counts.hits += 1;
                return Ok(&self.blocks.get(&pc).expect("just looked up").block);
            }
            self.counts.stale += 1;
        }
        // A refusal recorded at this address answers the question only if it is the same address in the same generation
        // AND the same word: the granules say the code has not changed, and the word says what was refused. It is asked
        // BEFORE the miss is counted, because a lookup that a cached refusal answers is not a miss: the builder is not
        // asked, nothing is built, and counting it as a miss made 19,300 refusal lookups in P0 read as a cache that did
        // not hold (docs/DECISIONS.md entry 696).
        if let Some(refusal) = self.refusals.get(&pc) {
            if refusal.key == key {
                if refusal.word == word {
                    self.counts.refused += 1;
                    return Err(refusal.error.clone());
                }
                self.counts.refusal_stale += 1;
            }
        }
        self.counts.misses += 1;
        // Validate after build: the key was read before the bytes, so a store that landed in between would install a
        // block built from code the key does not describe. The generation is read again after the build and the block is
        // thrown away if it moved (docs/DECISIONS.md entry 663). The budget is small because a guest that writes faster
        // than the builder can read is not something a longer loop fixes.
        let mut build = build;
        let mut key = key;
        let mut attempts = 0;
        loop {
            attempts += 1;
            let built = build();
            let after = key_for(pc, len, &generation);
            if after != key && attempts < BUILD_ATTEMPTS {
                // The next attempt reads the key before its bytes and installs only if its own validation read equals it,
                // so moving the key to the generation the validation just saw is what makes the rebuilt block's key the one
                // its bytes were read under. On the exhausted path below the key is deliberately left behind the table.
                key = after;
                self.counts.rebuilt += 1;
                continue;
            }
            if after != key {
                // The budget is spent and the code is still moving. The entry keeps the key that was read BEFORE the
                // build, which is deliberately behind the table: the next lookup computes the current key, finds it
                // different and rebuilds, so a block built while the code was moving can be run by the lookup that built
                // it and is never trusted afterwards. A key that is too new would be the one failure nobody recovers
                // from, because the entry would look fresh forever (docs/DECISIONS.md entry 663).
                self.counts.rebuilt += 1;
            }
            match built {
                Ok(block) => {
                    self.counts.built += 1;
                    self.blocks.insert(pc, Entry { block, key });
                    self.refusals.remove(&pc);
                    return Ok(&self.blocks.get(&pc).expect("just inserted").block);
                }
                Err(error) => {
                    self.counts.refusal_recorded += 1;
                    self.refusals.insert(
                        pc,
                        Refusal {
                            key,
                            word,
                            error: error.clone(),
                        },
                    );
                    return Err(error);
                }
            }
        }
    }

    /// How many refusals are held, and how many of them the generations have moved under.
    pub fn refusal_audit<G: Fn(u64) -> u64>(&self, generation: G) -> (usize, usize) {
        let mut stale = 0;
        for refusal in self.refusals.values() {
            if refusal
                .key
                .iter()
                .any(|(granule, recorded)| generation(*granule) != *recorded)
            {
                stale += 1;
            }
        }
        (self.refusals.len(), stale)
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
    fn a_refusal_is_served_from_the_cache_rather_than_asked_again() {
        let generations = table(4096);
        let mut cache: BlockCache<u32, &'static str> = BlockCache::new();
        let read = |addr: u64| generations[(addr / GRANULE) as usize];
        let mut asked = 0;
        for _ in 0..3 {
            let refused = cache.get_or_try_build(0x400, 16, read, 0xdead_beef, || {
                asked += 1;
                Err("unsupported")
            });
            assert_eq!(refused, Err("unsupported"));
        }
        assert_eq!(
            asked, 1,
            "the builder must be asked once, not once per visit"
        );
        assert_eq!(cache.counts().refusal_recorded, 1);
        assert_eq!(cache.counts().refused, 2);
    }

    #[test]
    fn a_refused_word_rewritten_into_a_supported_one_is_built() {
        let mut generations = table(4096);
        let mut cache: BlockCache<u32, &'static str> = BlockCache::new();
        let read = |addr: u64| generations[(addr / GRANULE) as usize];
        let refused = cache.get_or_try_build(0x400, 16, read, 0xdead_beef, || Err("unsupported"));
        assert_eq!(refused, Err("unsupported"));
        // The guest writes over the word, which is what bumps the interpreter's generation for that granule.
        generations[0x400 / GRANULE as usize] += 1;
        let built = *cache
            .get_or_try_build(
                0x400,
                16,
                |a| generations[(a / GRANULE) as usize],
                0xd503_201f,
                || Ok(7),
            )
            .expect("a supported word builds");
        assert_eq!(built, 7, "the refusal must not outlive the code it refused");
        assert_eq!(cache.counts().refusal_recorded, 1);
        assert_eq!(
            cache.refusals.len(),
            0,
            "a built block clears the refusal at its address"
        );
    }

    #[test]
    fn a_refusal_is_not_served_for_a_different_word_at_the_same_key() {
        let generations = table(4096);
        let mut cache: BlockCache<u32, &'static str> = BlockCache::new();
        let read = |addr: u64| generations[(addr / GRANULE) as usize];
        assert_eq!(
            cache.get_or_try_build(0x400, 16, read, 0xdead_beef, || Err("unsupported")),
            Err("unsupported")
        );
        // Same address, same generations, different word: the cache refuses by content, not by address, so the builder is
        // asked again rather than the old refusal being handed back.
        let built = *cache
            .get_or_try_build(0x400, 16, read, 0xd503_201f, || Ok(9))
            .expect("a different word builds");
        assert_eq!(built, 9);
        assert_eq!(
            cache.counts().refusal_stale,
            1,
            "the stale refusal must be counted, not hidden"
        );
    }

    #[test]
    fn the_refusal_audit_names_a_refusal_the_generations_have_moved_under() {
        let mut generations = table(4096);
        let mut cache: BlockCache<u32, &'static str> = BlockCache::new();
        let read = |addr: u64| generations[(addr / GRANULE) as usize];
        assert_eq!(
            cache.get_or_try_build(0x400, 16, read, 1, || Err("unsupported")),
            Err("unsupported")
        );
        assert_eq!(
            cache.refusal_audit(|a| generations[(a / GRANULE) as usize]),
            (1, 0)
        );
        generations[0x400 / GRANULE as usize] += 1;
        assert_eq!(
            cache.refusal_audit(|a| generations[(a / GRANULE) as usize]),
            (1, 1)
        );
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
