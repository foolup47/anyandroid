//! The host side of `java.io.File`: the only code that touches a real disk.
//!
//! A `File` in the app has an Android path (POSIX, `/` separated). The Java class does all the path
//! work and hands this module an absolute, canonical Android path (no `.`, no `..`, no empty
//! segment). The one rule: only paths under [`MOUNT`] translate to the host, to the same relative
//! place under the sandbox root `Vm::file_root`. Anything else is refused: it never reaches the host,
//! and the operation answers as if nothing were there. The sandbox root is the only host directory the
//! app can see, change or delete.
//!
//! Refused, not followed: a path outside the mount (which includes `..` that climbs out of it, a
//! host absolute path, a drive letter, a UNC path), a segment holding a character Windows treats
//! specially (`\ : * ? " < > |`, a control character), a Windows device name, a segment ending in a
//! dot or a space, and any path whose real location (symlinks and junctions resolved) is outside the
//! sandbox root.

use crate::natives::units;
use crate::{Vm, VmError};
use std::path::{Path, PathBuf};

/// The Android path that maps onto the sandbox root (`Environment.getExternalStorageDirectory()`).
pub const MOUNT: &str = "/storage/emulated/0";

type Ret = Result<Option<u64>, VmError>;

fn bad_segment(seg: &str) -> bool {
    if seg.is_empty() || seg == "." || seg == ".." || seg.ends_with('.') || seg.ends_with(' ') {
        return true;
    }
    if seg
        .chars()
        .any(|c| (c as u32) < 0x20 || "\\:*?\"<>|".contains(c))
    {
        return true;
    }
    let stem = seg
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    const DEVICES: &[&str] = &["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"];
    if DEVICES.contains(&stem.as_str()) {
        return true;
    }
    for p in ["COM", "LPT"] {
        if stem.len() == 4 && stem.starts_with(p) && stem.as_bytes()[3].is_ascii_digit() {
            return true;
        }
    }
    false
}

/// The host path for an absolute canonical Android path, or `None` when it is refused.
pub fn host_path(root: &Path, android: &str) -> Option<PathBuf> {
    let rest = if android == MOUNT {
        ""
    } else {
        android.strip_prefix(MOUNT)?.strip_prefix('/')?
    };
    let mut host = root.to_path_buf();
    if !rest.is_empty() {
        for seg in rest.split('/') {
            if bad_segment(seg) {
                return None;
            }
            host.push(seg);
        }
    }
    // Symlinks and junctions: the deepest part of the path that exists must really live under the root.
    let root_real = root.canonicalize().ok()?;
    let mut probe: &Path = &host;
    loop {
        if probe.symlink_metadata().is_ok() {
            let real = probe.canonicalize().ok()?;
            return real.starts_with(&root_real).then_some(host);
        }
        probe = probe.parent()?;
    }
}

fn arg_path(vm: &mut Vm, h: u32) -> Option<PathBuf> {
    if h == 0 {
        return None;
    }
    let s = String::from_utf16_lossy(&units(vm, h).ok()?);
    let root = vm.file_root.clone()?;
    host_path(&root, &s)
}

/// 0 nothing (or refused), 1 a file, 2 a directory.
fn stat(vm: &mut Vm, a: &[u32]) -> Ret {
    let k = match arg_path(vm, a[0]).and_then(|p| std::fs::metadata(p).ok()) {
        Some(m) if m.is_dir() => 2,
        Some(_) => 1,
        None => 0,
    };
    Ok(Some(k))
}

fn can_read(vm: &mut Vm, a: &[u32]) -> Ret {
    let ok = arg_path(vm, a[0]).is_some_and(|p| {
        if p.is_dir() {
            std::fs::read_dir(&p).is_ok()
        } else {
            std::fs::File::open(&p).is_ok()
        }
    });
    Ok(Some(ok as u64))
}

fn last_modified(vm: &mut Vm, a: &[u32]) -> Ret {
    let ms = arg_path(vm, a[0])
        .and_then(|p| std::fs::metadata(p).ok())
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    Ok(Some(ms))
}

fn length(vm: &mut Vm, a: &[u32]) -> Ret {
    let n = arg_path(vm, a[0])
        .and_then(|p| std::fs::metadata(p).ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .unwrap_or(0);
    Ok(Some(n))
}

/// Removes a file or an empty directory under the mount. The mount itself (the sandbox root) is
/// never removed.
fn delete(vm: &mut Vm, a: &[u32]) -> Ret {
    let is_mount = a[0] != 0
        && units(vm, a[0])
            .map(|u| String::from_utf16_lossy(&u) == MOUNT)
            .unwrap_or(false);
    let ok = !is_mount
        && arg_path(vm, a[0]).is_some_and(|p| match std::fs::symlink_metadata(&p) {
            Ok(m) if m.is_dir() => std::fs::remove_dir(&p).is_ok(),
            Ok(_) => std::fs::remove_file(&p).is_ok(),
            Err(_) => false,
        });
    Ok(Some(ok as u64))
}

/// True only when the directory did not exist and was created, with its parents.
fn mkdirs(vm: &mut Vm, a: &[u32]) -> Ret {
    let ok = arg_path(vm, a[0]).is_some_and(|p| !p.exists() && std::fs::create_dir_all(&p).is_ok());
    Ok(Some(ok as u64))
}

/// The names in a directory, sorted (the framework's order is unspecified), or null.
fn list(vm: &mut Vm, a: &[u32]) -> Ret {
    let Some(p) = arg_path(vm, a[0]) else {
        return Ok(Some(0));
    };
    let Ok(rd) = std::fs::read_dir(p) else {
        return Ok(Some(0));
    };
    let mut names: Vec<String> = rd
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    names.sort();
    Ok(Some(vm.new_string_array(&names)? as u64))
}

pub fn register(vm: &mut Vm) {
    const C: &str = "Ljava/io/HostFiles;";
    let t: &[(&str, crate::NativeFn)] = &[
        ("stat(Ljava/lang/String;)I", stat),
        ("canRead(Ljava/lang/String;)Z", can_read),
        ("lastModified(Ljava/lang/String;)J", last_modified),
        ("length(Ljava/lang/String;)J", length),
        ("delete(Ljava/lang/String;)Z", delete),
        ("mkdirs(Ljava/lang/String;)Z", mkdirs),
        ("list(Ljava/lang/String;)[Ljava/lang/String;", list),
    ];
    for (sig, f) in t {
        vm.register_native(&format!("{C}->{sig}"), *f);
    }
}
