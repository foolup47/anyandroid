//! What this runtime requires of the host it runs on, checked once and named when it is missing (docs/DECISIONS.md entry
//! 901).
//!
//! The translator emits SSE4.1 in two places, and one of them is on the arithmetic path rather than on a form a fixture may
//! refuse: `roundsd` and `roundss` for FRINTN and its siblings, and `pcmpeqq` in the default-NaN rule, which every `fadd`,
//! `fsub`, `fmul` and `fdiv` carries. On an x86-64 host without SSE4.1 the `pcmpeqq` opcode is not reserved: it executes as
//! something else and the rule compares the wrong bits, so a guest's invalid operation answers a wrong NaN with no other
//! symptom anywhere - a wrong answer that looks like a right one, which is the class this tree refuses to ship.
//!
//! The check is CPUID leaf 1, ECX bit 19, taken once per process before any guest code is built. A host that lacks it is
//! refused by name rather than run and hoped for, and the decision is kept as data so a row can put a fabricated feature
//! set through it on a host that does have the feature.

/// The feature this runtime requires beyond the x86-64 baseline, as a refusal names it.
pub const REQUIRED: &str = "sse4.1";

/// SSE4.1 in CPUID leaf 1, ECX.
pub const SSE41_ECX: u32 = 1 << 19;

/// What the host reports, kept as a value so the decision can be exercised against a fabricated one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Features {
    /// The highest basic CPUID leaf the host answers, from leaf 0 in EAX.
    pub max_basic_leaf: u32,
    /// CPUID leaf 1 in ECX: the feature bits this check reads.
    pub leaf1_ecx: u32,
}

impl Features {
    /// What this host reports. A leaf the host does not answer reads as zero features rather than as a fault: the refusal
    /// that follows names the feature, which is what a reader needs, and a CPUID the host does not implement is not an
    /// error this code can do anything else with.
    pub fn detect() -> Features {
        #[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
        {
            let max_basic_leaf = std::arch::x86_64::__cpuid(0).eax;
            let leaf1_ecx = if max_basic_leaf >= 1 {
                std::arch::x86_64::__cpuid(1).ecx
            } else {
                0
            };
            Features {
                max_basic_leaf,
                leaf1_ecx,
            }
        }
        #[cfg(not(any(target_arch = "x86_64", target_arch = "x86")))]
        {
            Features {
                max_basic_leaf: 0,
                leaf1_ecx: 0,
            }
        }
    }

    /// Whether the host reports SSE4.1. Leaf 1 has to be answered at all: a host whose highest basic leaf is below 1 has no
    /// leaf 1 to read a feature bit out of, and a fabricated set with the bit set and no leaf 1 is not a host with SSE4.1.
    pub fn has_sse41(&self) -> bool {
        self.max_basic_leaf >= 1 && self.leaf1_ecx & SSE41_ECX != 0
    }
}

/// The feature this feature set lacks, or `None` when it has everything this runtime needs.
pub fn missing(features: &Features) -> Option<&'static str> {
    if features.has_sse41() {
        None
    } else {
        Some(REQUIRED)
    }
}

/// The name of the row's lever for a fabricated feature set. The row that drives the refusal path has to run on the same
/// host as the rest of the tree, and that host has the feature, so the refusal is reached by fabricating the one thing the
/// check reads rather than by finding a CPU without it. The value names the feature to pretend is absent; any other value is
/// ignored, so a typo in a row cannot silently turn the check off.
pub const ASSUME_MISSING: &str = "ANYANDROID_ASSUME_MISSING";

/// The feature set this process is to be judged on: the host's own, unless the row has fabricated one.
pub fn features() -> Features {
    match std::env::var(ASSUME_MISSING) {
        Ok(v) if v.trim() == REQUIRED => Features {
            max_basic_leaf: 1,
            leaf1_ecx: 0,
        },
        _ => Features::detect(),
    }
}

/// What this process lacks, computed once. The builder asks on every block and the answer cannot change within a process,
/// so the CPUID runs once and the rest is a load.
pub fn missing_here() -> Option<&'static str> {
    static ONCE: std::sync::OnceLock<Option<&'static str>> = std::sync::OnceLock::new();
    *ONCE.get_or_init(|| missing(&features()))
}

/// Refuse to run on a host that lacks what this runtime requires, naming it.
pub fn require() -> Result<(), String> {
    match missing_here() {
        None => Ok(()),
        Some(feature) => Err(format!(
            "this runtime needs {feature} and the host does not report it: refusing to run translated code rather than \
             executing it with a comparison that is wrong in a way nothing would catch"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The decision, against fabricated feature sets rather than this host's. The row drives the same three through the
    /// builder, and this test is what holds the decision itself: a host without the bit is refused, a host with it is not,
    /// and a host that does not answer leaf 1 is refused however its ECX is fabricated.
    #[test]
    fn the_required_feature_is_read_out_of_the_feature_set() {
        assert_eq!(
            missing(&Features {
                max_basic_leaf: 1,
                leaf1_ecx: 0
            }),
            Some(REQUIRED),
            "a host that reports no SSE4.1 must be refused by name"
        );
        assert_eq!(
            missing(&Features {
                max_basic_leaf: 1,
                leaf1_ecx: SSE41_ECX
            }),
            None,
            "a host that reports SSE4.1 must not be refused"
        );
        assert_eq!(
            missing(&Features {
                max_basic_leaf: 0,
                leaf1_ecx: SSE41_ECX
            }),
            Some(REQUIRED),
            "a host that answers no leaf 1 has no feature bit to read, whatever the fabricated ECX says"
        );
        assert_eq!(
            missing(&Features {
                max_basic_leaf: 1,
                leaf1_ecx: SSE41_ECX | (1 << 20) | (1 << 27)
            }),
            None,
            "other features beside SSE4.1 must not change the answer"
        );
    }
}
