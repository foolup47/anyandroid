//! Which java.* methods do real apps call? Counts invoke references per method across APKs,
//! so Java core library work can be ordered by actual use.
//! Usage: cargo run --release -p anyandroid-vm --example javause -- app.apk [app.apk ...]
use anyandroid_dex::Dex;
use anyandroid_vm::stats::insn_units;
use std::collections::HashMap;

fn main() {
    let apks: Vec<String> = std::env::args().skip(1).collect();
    if apks.is_empty() {
        eprintln!("usage: javause <app.apk|classes.dex>...");
        std::process::exit(2);
    }
    let mut per_method: HashMap<String, u64> = HashMap::new();
    let mut per_class: HashMap<String, u64> = HashMap::new();
    let mut total: u64 = 0;
    let mut android: HashMap<String, u64> = HashMap::new();
    let mut custom: u64 = 0;

    for apk in &apks {
        let mut dexes: Vec<Dex> = Vec::new();
        if apk.ends_with(".dex") {
            match std::fs::read(apk).map(Dex::parse) {
                Ok(Ok(d)) => dexes.push(d),
                _ => {
                    eprintln!("{apk}: cannot read as dex");
                    continue;
                }
            }
        } else {
            for i in 0..32 {
                let name = if i == 0 {
                    "classes.dex".to_string()
                } else {
                    format!("classes{}.dex", i + 1)
                };
                let Ok(f) = std::fs::File::open(apk) else {
                    eprintln!("cannot open {apk}");
                    break;
                };
                let Ok(bytes) = anyandroid_apk::read_entry(f, &name, 256 << 20) else {
                    continue;
                };
                match Dex::parse(bytes) {
                    Ok(d) => dexes.push(d),
                    Err(e) => eprintln!("{apk}:{name}: {e}"),
                }
            }
        }
        for dex in &dexes {
            for def in 0..dex.class_defs.len() {
                let Ok(cd) = dex.class_data(def) else {
                    continue;
                };
                for m in cd.direct_methods.iter().chain(cd.virtual_methods.iter()) {
                    let Some(code) = &m.code else { continue };
                    let insns = &code.insns;
                    let mut pc = 0usize;
                    while pc < insns.len() {
                        let op = (insns[pc] & 0xff) as u8;
                        if matches!(op, 0xfc | 0xfd) {
                            custom += 1;
                        }
                        if matches!(op, 0x6e..=0x72 | 0x74..=0x78 | 0xfa | 0xfb) {
                            if let Some(&raw) = insns.get(pc + 1) {
                                let mi = raw as u32;
                                if let Some(id) = dex.methods.get(mi as usize) {
                                    let cls = dex.type_name(id.class_idx.into());
                                    if cls.starts_with("Landroid/") {
                                        let sig = dex
                                            .method_sig(mi)
                                            .unwrap_or_else(|_| format!("{cls}->?"));
                                        *android.entry(sig).or_default() += 1;
                                    }
                                    if cls.starts_with("Ljava/") {
                                        let sig = dex
                                            .method_sig(mi)
                                            .unwrap_or_else(|_| format!("{cls}->?"));
                                        *per_method.entry(sig).or_default() += 1;
                                        *per_class.entry(cls).or_default() += 1;
                                        total += 1;
                                    }
                                }
                            }
                        }
                        pc += insn_units(insns, pc);
                    }
                }
            }
        }
    }

    let mut m: Vec<(&String, &u64)> = per_method.iter().collect();
    m.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    let mut c: Vec<(&String, &u64)> = per_class.iter().collect();
    c.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    println!(
        "java.* invoke references: {total}  distinct methods: {}",
        m.len()
    );
    let func: u64 = per_class
        .iter()
        .filter(|(k, _)| k.starts_with("Ljava/util/function/"))
        .map(|(_, n)| *n)
        .sum();
    println!(
        "java.util.function invoke references: {func}  invoke-custom/-range instructions (lambdas, string concat): {custom}"
    );
    if let Ok(path) = std::env::var("JAVAUSE_ANDROID_OUT") {
        let mut a: Vec<_> = android.iter().collect();
        a.sort_by(|x, y| y.1.cmp(x.1).then(x.0.cmp(y.0)));
        let text: String = a.iter().map(|(k, n)| format!("{n}\t{k}\n")).collect();
        std::fs::write(path, text).expect("write android usage");
    }
    println!("\n== top classes ==");
    for (name, n) in c.iter().take(30) {
        println!("{n:8}  {name}");
    }
    let mut cum: u64 = 0;
    let mut marks = vec![10usize, 25, 50, 100, 200, 400, 800, 1600];
    marks.retain(|&k| k <= m.len());
    let mut cov = Vec::new();
    for (i, (_, n)) in m.iter().enumerate() {
        cum += **n;
        if marks.first() == Some(&(i + 1)) {
            marks.remove(0);
            cov.push(format!(
                "top {:<5} = {:.1}% of references",
                i + 1,
                100.0 * cum as f64 / total as f64
            ));
        }
    }
    println!("\n== coverage ==");
    for line in cov {
        println!("{line}");
    }
    println!("\n== top methods ==");
    for (sig, n) in m.iter().take(80) {
        println!("{n:8}  {sig}");
    }
}
