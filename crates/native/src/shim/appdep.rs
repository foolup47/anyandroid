//! The application's own dependency: no names bound here, and why (docs/DECISIONS.md entries 94 and 132).
//!
//! Four names used to bind here as stand-ins: `ZSTD_trace_compress_begin`, `ZSTD_trace_compress_end`,
//! `ZSTD_trace_decompress_begin` and `ZSTD_trace_decompress_end`. The object imports them weak, and the stand-ins
//! answered them so that the load could complete, with a call ending the process.
//!
//! They are gone because nothing provides them. The census read the eight platform version scripts the pinned
//! object's own libraries resolve against, and none of them exports any of the four (entry 128). A weak import that
//! nothing provides resolves to zero, which is the object's own "I can do without this" answer. A stand-in that
//! answers it instead hands the name a value nothing has, which is the failure entry 94 forbids, in the other
//! direction. Entry 94's rule is that a symbol with a value must not resolve to a zero stub, and a weak import with
//! no provider has no value at all, so leaving it unresolved is not that failure.
//!
//! The module stays, empty, because the shape it names is still real: an application-dependency stand-in is what a
//! name would be if the application's own library were expected to provide it and this loader carried no such
//! library. Nothing here compresses or decompresses anything, and in a real run the application's own zstd provides
//! these four names.

use super::Entry;

/// Nothing, today: the four names this module used to answer are left unresolved as weak imports instead.
pub fn entries() -> Vec<Entry> {
    Vec::new()
}
