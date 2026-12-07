//! The math family (docs/DECISIONS.md entry 90).
//!
//! Every name here takes and returns `double` or `float`, or takes one of those and a pointer to a scalar
//! the caller owns. Both are the same width and the same IEEE format on both hosts, which is the whole
//! reason this family is safe to bind: nothing crosses the boundary that either side could lay out
//! differently. The two exceptions in the object's import list are `lround` and `lroundf`, which return
//! `long` and so depend on the host's `long` width; they are in `super::posix` (Linux only) and are
//! refused on Windows with the width printed.

use core::ffi::c_int;

use super::{Entry, DOUBLE, FLOAT};

mod host {
    use core::ffi::c_int;
    extern "C" {
        pub fn acos(x: f64) -> f64;
        pub fn acosf(x: f32) -> f32;
        pub fn asin(x: f64) -> f64;
        pub fn asinf(x: f32) -> f32;
        pub fn atan(x: f64) -> f64;
        pub fn atan2(y: f64, x: f64) -> f64;
        pub fn atan2f(y: f32, x: f32) -> f32;
        pub fn cos(x: f64) -> f64;
        pub fn cosf(x: f32) -> f32;
        pub fn sin(x: f64) -> f64;
        pub fn tan(x: f64) -> f64;
        pub fn tanf(x: f32) -> f32;
        pub fn exp(x: f64) -> f64;
        pub fn exp2(x: f64) -> f64;
        pub fn exp2f(x: f32) -> f32;
        pub fn expm1(x: f64) -> f64;
        pub fn log(x: f64) -> f64;
        pub fn log10(x: f64) -> f64;
        pub fn log10f(x: f32) -> f32;
        pub fn log2(x: f64) -> f64;
        pub fn log2f(x: f32) -> f32;
        pub fn logf(x: f32) -> f32;
        pub fn pow(x: f64, y: f64) -> f64;
        pub fn powf(x: f32, y: f32) -> f32;
        pub fn fmod(x: f64, y: f64) -> f64;
        pub fn fmodf(x: f32, y: f32) -> f32;
        pub fn fma(x: f64, y: f64, z: f64) -> f64;
        pub fn frexp(x: f64, e: *mut c_int) -> f64;
        pub fn ldexp(x: f64, e: c_int) -> f64;
        pub fn modf(x: f64, i: *mut f64) -> f64;
    }
}

macro_rules! bind {
    ($name:ident ( $($a:ident : $t:ty),* $(,)? ) -> $r:ty) => {
        #[allow(clippy::missing_safety_doc)]
        pub unsafe extern "sysv64" fn $name($($a: $t),*) -> $r {
            unsafe { host::$name($($a),*) }
        }
    };
}

bind!(acos(x: f64) -> f64);
bind!(acosf(x: f32) -> f32);
bind!(asin(x: f64) -> f64);
bind!(asinf(x: f32) -> f32);
bind!(atan(x: f64) -> f64);
bind!(atan2(y: f64, x: f64) -> f64);
bind!(atan2f(y: f32, x: f32) -> f32);
bind!(cos(x: f64) -> f64);
bind!(cosf(x: f32) -> f32);
bind!(sin(x: f64) -> f64);
bind!(tan(x: f64) -> f64);
bind!(tanf(x: f32) -> f32);
bind!(exp(x: f64) -> f64);
bind!(exp2(x: f64) -> f64);
bind!(exp2f(x: f32) -> f32);
bind!(expm1(x: f64) -> f64);
bind!(log(x: f64) -> f64);
bind!(log10(x: f64) -> f64);
bind!(log10f(x: f32) -> f32);
bind!(log2(x: f64) -> f64);
bind!(log2f(x: f32) -> f32);
bind!(logf(x: f32) -> f32);
bind!(pow(x: f64, y: f64) -> f64);
bind!(powf(x: f32, y: f32) -> f32);
bind!(fmod(x: f64, y: f64) -> f64);
bind!(fmodf(x: f32, y: f32) -> f32);
bind!(fma(x: f64, y: f64, z: f64) -> f64);
bind!(frexp(x: f64, e: *mut c_int) -> f64);
bind!(ldexp(x: f64, e: c_int) -> f64);
bind!(modf(x: f64, i: *mut f64) -> f64);

macro_rules! table {
    ($( ($name:literal, $f:path, $shape:expr) ),* $(,)?) => {
        vec![ $( Entry { name: $name, addr: $f as *const () as usize, shape: $shape } ),* ]
    };
}

pub fn entries() -> Vec<Entry> {
    table![
        ("acos", acos, DOUBLE),
        ("acosf", acosf, FLOAT),
        ("asin", asin, DOUBLE),
        ("asinf", asinf, FLOAT),
        ("atan", atan, DOUBLE),
        ("atan2", atan2, DOUBLE),
        ("atan2f", atan2f, FLOAT),
        ("cos", cos, DOUBLE),
        ("cosf", cosf, FLOAT),
        ("sin", sin, DOUBLE),
        ("tan", tan, DOUBLE),
        ("tanf", tanf, FLOAT),
        ("exp", exp, DOUBLE),
        ("exp2", exp2, DOUBLE),
        ("exp2f", exp2f, FLOAT),
        ("expm1", expm1, DOUBLE),
        ("log", log, DOUBLE),
        ("log10", log10, DOUBLE),
        ("log10f", log10f, FLOAT),
        ("log2", log2, DOUBLE),
        ("log2f", log2f, FLOAT),
        ("logf", logf, FLOAT),
        ("pow", pow, DOUBLE),
        ("powf", powf, FLOAT),
        ("fmod", fmod, DOUBLE),
        ("fmodf", fmodf, FLOAT),
        ("fma", fma, DOUBLE),
        ("frexp", frexp, DOUBLE),
        ("ldexp", ldexp, DOUBLE),
        ("modf", modf, DOUBLE),
    ]
}
