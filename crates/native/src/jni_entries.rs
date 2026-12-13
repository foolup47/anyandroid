//! The length of the JNI native interface table, in one place both tables read.
//!
//! `crates/native`'s environment and the loader's runner each build a table of JNI environment entries, and
//! before this file they each wrote the length themselves: `ENTRIES` here as 232 and `JNI_ENV_ENTRIES` in
//! `crates/loader/examples/elfrun.rs` as 233. Two literals that agree or not without anything failing is the
//! defect, so the number lives here and both include this file by path (docs/DECISIONS.md entry 364).
//!
//! The number is not chosen. `fixtures/jni/jni.h` is Android's `libnativehelper/include_jni/jni.h`, and its
//! `struct JNINativeInterface` has 233 members: four reserved words and 229 entries, `GetVersion` at 4 and
//! `GetObjectRefType` last at 232. `scripts/jni-table.py` reads that header and refuses a constant that does
//! not match it, and `scripts/row-jni-table.sh` runs it.

/// The number of entries in the JNI 1.6 native interface table: indices 0 to 232 inclusive.
pub const ENTRIES: usize = 233;
