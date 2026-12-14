//! The JNI entries that are safe to call while an exception is pending.
//!
//! The set is the specification's, not this tree's choice. The JNI specification's design chapter, "Exception
//! Handling" (https://docs.oracle.com/en/java/javase/21/docs/specs/jni/design.html), says: "After an exception has been
//! raised, the native code must first clear the exception before making other JNI calls. When there is a pending
//! exception, the JNI functions that are safe to call are:" and then lists them. This file is that list, by the index
//! the pinned header gives each name, and nothing else.
//!
//! Two things about the list as it lands here:
//!
//! * `Release<Type>ArrayElements()` is eight functions in the header, one per element type, and all eight are here.
//! * `DetachCurrentThread()` is in the specification's list and is not in this table, because it is an entry of the
//!   `JavaVM` interface table rather than of `JNIEnv` (index 4 there). This environment models the environment table
//!   only; when the `JavaVM` table exists, its safe set is this question asked of that table.
//!
//! The set is deliberately the wide reading. Refusing an entry a native legitimately calls while an exception is
//! pending is the failure that reaches real applications - the check, delete, return pattern every JNI native uses -
//! while allowing one the specification does not list costs a native that was already doing something undefined
//! (docs/DECISIONS.md entry 369).
//!
//! `scripts/jni-pending-safe.py` reads the header for the index of every name here and refuses an index whose header
//! name is not the one written, and `scripts/row-jni-pending.sh` runs it.

/// The `JNIEnv` entries the specification allows with a pending exception, by the header's index.
pub const SAFE: &[(usize, &str)] = &[
    (15, "ExceptionOccurred"),
    (16, "ExceptionDescribe"),
    (17, "ExceptionClear"),
    (228, "ExceptionCheck"),
    (166, "ReleaseStringChars"),
    (170, "ReleaseStringUTFChars"),
    (225, "ReleaseStringCritical"),
    (191, "ReleaseBooleanArrayElements"),
    (192, "ReleaseByteArrayElements"),
    (193, "ReleaseCharArrayElements"),
    (194, "ReleaseShortArrayElements"),
    (195, "ReleaseIntArrayElements"),
    (196, "ReleaseLongArrayElements"),
    (197, "ReleaseFloatArrayElements"),
    (198, "ReleaseDoubleArrayElements"),
    (223, "ReleasePrimitiveArrayCritical"),
    (23, "DeleteLocalRef"),
    (22, "DeleteGlobalRef"),
    (227, "DeleteWeakGlobalRef"),
    (218, "MonitorExit"),
    (19, "PushLocalFrame"),
    (20, "PopLocalFrame"),
];

/// Whether `index` is one of the entries the specification allows while an exception is pending.
pub fn safe(index: usize) -> bool {
    SAFE.iter().any(|(at, _)| *at == index)
}
