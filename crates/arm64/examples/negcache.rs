//! Show the negative cache doing the three things a cache of refusals has to do, on a guest image built here.
//!
//! usage: negcache
//!
//! The three lines are the ones a reader needs in order to believe the cache rather than the timing: what was refused
//! and cached, what invalidated it, and what the second lookup returned. A cache whose invalidation is only asserted by a
//! passing test is a cache whose invalidation is assumed (docs/DECISIONS.md entry 640).
use anyandroid_arm64::block::Translator;
use std::cell::RefCell;
use std::process::ExitCode;

fn main() -> ExitCode {
    // `--no-bump` leaves the granule's generation alone when the word is rewritten, which is the one way this cache can be
    // wrong: the row runs it and requires the example to fail, so the verdict below is shown able to fail rather than only
    // able to pass.
    let bump = !std::env::args().any(|a| a == "--no-bump");
    // A guest image: one word the builder does not cover, then one it does, at 0x1000 and 0x1004.
    let unsupported = 0x0000_0000u32; // udf: not a form this builder covers
    let supported = 0xd65f_03c0u32; // ret: a form it does
    let mut image = vec![0u8; 0x2000];
    image[0x1000..0x1004].copy_from_slice(&unsupported.to_le_bytes());
    image[0x1004..0x1008].copy_from_slice(&supported.to_le_bytes());

    // The interpreter's generation counters, one per granule, bumped when the guest writes to that granule.
    let generations = RefCell::new(vec![0u64; 0x2000 / 128 + 1]);
    let read = |addr: u64| generations.borrow()[(addr / 128) as usize];

    let mut t = Translator::new(8);
    // The result is turned into owned values before the counts are read: the block borrows the translator, and a borrow
    // held across the counts would be a compile error rather than a wrong line.
    let first = t
        .block_at(&image, 0x1000, read)
        .map(|_| ())
        .map_err(|error| format!("{error:?}"));
    let counts = t.counts();
    println!(
        "negcache: first lookup at 0x1000: {:?}; cached refusals {}, refused from cache {}, blocks built {}",
        first.as_ref().err(),
        t.refusal_count(),
        counts.refused,
        counts.built
    );

    let second = t
        .block_at(&image, 0x1000, read)
        .map(|_| ())
        .map_err(|error| format!("{error:?}"));
    let counts = t.counts();
    println!(
        "negcache: second lookup at 0x1000 with nothing changed: {:?}; refused from cache {}, builder asked {} time(s)",
        second.as_ref().err(),
        counts.refused,
        counts.refusal_recorded
    );

    // The guest rewrites the word, which bumps the granule's generation: the refusal must not survive it.
    image[0x1000..0x1004].copy_from_slice(&supported.to_le_bytes());
    if bump {
        generations.borrow_mut()[0x1000 / 128] += 1;
    }
    let third = t
        .block_at(&image, 0x1000, read)
        .map(|_| ())
        .map_err(|error| format!("{error:?}"));
    let counts = t.counts();
    println!(
        "negcache: third lookup after the word was rewritten and its granule's generation bumped: {:?}; blocks built {}, refusals held {}",
        third.as_ref().map(|_| "built"),
        counts.built,
        t.refusal_count()
    );

    if second.is_err() && third.is_ok() && counts.refused == 1 {
        println!("negcache: the refusal was served once from the cache and did not outlive the code it refused");
        ExitCode::SUCCESS
    } else {
        println!("negcache: FAILED: the cache did not behave as the three lines above describe");
        ExitCode::FAILURE
    }
}
