//! The real-object probe: the shape an NDK-built `.so` has before anything Bionic is involved
//! (docs/DECISIONS.md entry 87).
//!
//! Three loads of the same object, in the order a reader needs them:
//!
//! 1. with nothing registered, so the module its `DT_NEEDED` names is missing: the load must be refused
//!    and the refusal must name the module;
//! 2. with the dependency loaded, and a host table that offers the name it wants at the wrong version:
//!    the load must be refused and the refusal must carry the name and the version;
//! 3. with that version in the table: the object loads, and each call returns the number its own version
//!    answers with, so the value that comes back says which definition ran.
//!
//! It prints which hash table answered each lookup, the versions it resolved, the values the calls
//! returned, and the registry the `DT_NEEDED` lookup and the thread-local module id share.
//!
//! The host functions are `extern "sysv64"` for the same reason the crate's call types are (entry 83):
//! the object calls them with the System V ABI, and a Windows host's own convention would put the
//! argument in a register the object never reads.

use anyandroid_native::syms::Hash;
use anyandroid_native::{registered_modules, Host, Image, SysV1};

/// The argument every versioned call is given. Small and non-zero, so an argument that went to the
/// wrong place shows up in the result.
const ARG: i64 = 5;

/// The dependency's constant, from `tests/fixture/dep_fixture.c`.
const DEP_ANSWER: i64 = 0x0d3b;

/// The three host definitions, one per version. Each adds a different number, so the value a call
/// returns names the version that ran and not merely that something resolved.
unsafe extern "sysv64" fn host_ver_v2(v: i64) -> i64 {
    v + 200
}

unsafe extern "sysv64" fn host_ver_v1(v: i64) -> i64 {
    v + 100
}

unsafe extern "sysv64" fn host_gone_v9(v: i64) -> i64 {
    v + 900
}

fn main() {
    let mut args = std::env::args().skip(1);
    let (path, dep_path) = match (args.next(), args.next()) {
        (Some(p), Some(d)) => (p, d),
        _ => {
            eprintln!("usage: real <object.so> <dependency.so>");
            std::process::exit(2);
        }
    };
    println!("real-object probe (docs/DECISIONS.md entry 87)");
    println!("host: {} {}", std::env::consts::OS, std::env::consts::ARCH);
    let data = std::fs::read(&path).expect("read the object");
    let dep_data = std::fs::read(&dep_path).expect("read the dependency");
    println!("object: {path}, {} bytes", data.len());
    println!("dependency: {dep_path}, {} bytes", dep_data.len());

    // The host's table: the two versions of `host_ver` the object imports, and nothing else yet.
    let mut host = Host::new();
    host.add_version("host_ver", "HOST_2", host_ver_v2 as SysV1 as usize)
        .add_version("host_ver", "HOST_1", host_ver_v1 as SysV1 as usize);
    println!("host table: {:?}", host.names());
    println!("modules registered: {:?}", registered_modules());

    // 1. The dependency is not registered, so the name in DT_NEEDED resolves to nothing. The file lookup is switched off
    // for this probe, because since entry 494 the loader finds a dependency file beside the object by itself - the probe
    // is about the registry, not about the search.
    std::env::set_var("ANYANDROID_NO_DEPENDENCY_FILES", "1");
    let mut refused_module = false;
    match Image::load_with(&path, data.clone(), &host) {
        Ok(_) => {
            println!("load accepted an object whose DT_NEEDED names no module: that is the defect")
        }
        Err(e) => {
            println!("load refused: {e}");
            refused_module = e.to_string().contains("libdep.so")
                && e.to_string().contains("no module by that name");
        }
    }

    std::env::remove_var("ANYANDROID_NO_DEPENDENCY_FILES");

    // The dependency, loaded on its own: it needs nothing, so an empty table is the whole of it.
    let dep = match Image::load_with(&dep_path, dep_data, &Host::new()) {
        Ok(i) => i,
        Err(e) => {
            println!("dependency load failed: {e}");
            std::process::exit(1);
        }
    };
    println!(
        "dependency: soname {}, module id {}, load base {:#x}, hash table {}",
        dep.info.name,
        dep.module,
        dep.base,
        dep.info.tables().hash()
    );
    println!("modules registered: {:?}", registered_modules());

    // 2. The dependency answers its own name now. The host still offers `host_gone` only at HOST_8,
    //    while the object asks for HOST_9: a lookup that compared names and ignored versions would
    //    accept this load, and it must not.
    host.add_version("host_gone", "HOST_8", host_gone_v9 as SysV1 as usize);
    println!("host table: {:?}", host.names());
    let mut refused_version = false;
    match Image::load_with(&path, data.clone(), &host) {
        Ok(_) => println!("load accepted a version the host does not offer: that is the defect"),
        Err(e) => {
            println!("load refused: {e}");
            let text = e.to_string();
            refused_version = text.contains("host_gone@HOST_9") && text.contains("HOST_9");
        }
    }

    // 3. The version the object asks for.
    host.add_version("host_gone", "HOST_9", host_gone_v9 as SysV1 as usize);
    println!("host table: {:?}", host.names());
    let image = match Image::load_with(&path, data, &host) {
        Ok(i) => i,
        Err(e) => {
            println!("load failed: {e}");
            std::process::exit(1);
        }
    };
    println!(
        "object: soname {}, module id {}, load base {:#x}, span {} bytes ({} pages)",
        image.info.name,
        image.module,
        image.base,
        image.size,
        image.size / 4096
    );
    println!("object hash table: {}", image.info.tables().hash());
    println!("needed: {:?}", image.needed);
    for s in &image.segments {
        println!(
            "pt_load[{}]: vaddr {:#x} offset {:#x} filesz {} memsz {} prot {} mapped at {:#x}",
            s.index,
            s.vaddr,
            s.offset,
            s.filesz,
            s.memsz,
            prot(s.prot),
            s.mapped_at
        );
    }
    let mut kinds: Vec<(u32, usize)> = Vec::new();
    for (k, _) in &image.relocations {
        match kinds.iter_mut().find(|(kk, _)| kk == k) {
            Some((_, n)) => *n += 1,
            None => kinds.push((*k, 1)),
        }
    }
    let counts: Vec<String> = kinds
        .iter()
        .map(|(k, n)| format!("type {k} x{n}"))
        .collect();
    println!(
        "relocations: {} applied ({})",
        image.relocations.len(),
        counts.join(", ")
    );
    for name in ["real_dep", "real_default", "real_old", "real_gone"] {
        let (at, ty) = image.symbol(name).expect(name);
        let found = image.info.find(name).expect(name);
        println!(
            "symbol {name}: {at:#x} (st_info type {ty}, version {}, default {}, through the {})",
            found.version.as_deref().unwrap_or("none"),
            found.default,
            image.info.tables().hash().kind()
        );
    }
    for line in &image.resolutions {
        println!("resolved: {line}");
    }
    println!("modules registered: {:?}", registered_modules());

    let real_dep = image.entry0("real_dep").expect("real_dep");
    let real_default = image.entry1("real_default").expect("real_default");
    let real_old = image.entry1("real_old").expect("real_old");
    let real_gone = image.entry1("real_gone").expect("real_gone");
    // The four calls: everything below runs the object's own code, and the object's own PLT is what
    // reaches the dependency and the host.
    let dep_value = unsafe { real_dep() };
    let default_value = unsafe { real_default(ARG) };
    let old_value = unsafe { real_old(ARG) };
    let gone_value = unsafe { real_gone(ARG) };
    println!("real_dep() returned {dep_value:#x}");
    println!("real_default({ARG}) through the default version returned {default_value}");
    println!("real_old({ARG}) through the non-default version returned {old_value}");
    println!("real_gone({ARG}) through the version the first attempt lacked returned {gone_value}");

    let registry = registered_modules();
    let checks: [(&str, bool); 10] = [
        (
            "the load is refused while the module DT_NEEDED names is not registered",
            refused_module,
        ),
        (
            "the name that matched is the soname in DT_NEEDED, not a path",
            dep.info.name == "libdep.so" && image.needed == vec!["libdep.so".to_string()],
        ),
        (
            "a name offered at the wrong version is refused, and the refusal carries name and version",
            refused_version,
        ),
        (
            "the object's own symbol table is the GNU hash table",
            matches!(image.info.tables().hash(), Hash::Gnu { .. }),
        ),
        (
            "the dependency was resolved through its own hash table",
            image
                .resolutions
                .iter()
                .any(|r| r.contains("module libdep.so through its gnu hash")),
        ),
        (
            "one registry: the dependency is module 1 and the object is module 2",
            registry
                == vec![
                    (1u64, "libdep.so".to_string()),
                    (2u64, "libreal.so".to_string()),
                ],
        ),
        (
            "real_dep() returned the dependency's constant",
            dep_value == DEP_ANSWER,
        ),
        (
            "the unversioned reference ran the default version, HOST_2",
            default_value == ARG + 200,
        ),
        (
            "the explicit reference ran HOST_1, not the default",
            old_value == ARG + 100,
        ),
        (
            "the reference the host first lacked ran HOST_9",
            gone_value == ARG + 900,
        ),
    ];
    let failed = checks.iter().filter(|(_, ok)| !*ok).count();
    for (what, ok) in &checks {
        println!("check: {what}: {}", if *ok { "ok" } else { "FAILED" });
    }
    println!(
        "checks: {} of {} passed",
        checks.len() - failed,
        checks.len()
    );
    if failed > 0 {
        std::process::exit(1);
    }
}

fn prot(p: u32) -> String {
    format!(
        "{}{}{}",
        if p & anyandroid_native::sys::PROT_READ != 0 {
            'r'
        } else {
            '-'
        },
        if p & anyandroid_native::sys::PROT_WRITE != 0 {
            'w'
        } else {
            '-'
        },
        if p & anyandroid_native::sys::PROT_EXEC != 0 {
            'x'
        } else {
            '-'
        }
    )
}
