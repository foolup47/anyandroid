//! Survey: run static primitive-only methods of a real APK's classes.dex with sample arguments.
//! Usage: cargo run --release -p anyandroid-vm --example survey -- app.apk [classes.dex]
use anyandroid_dex::Dex;
use anyandroid_vm::{Vm, VmError};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let apk = &args[1];
    let entry = args.get(2).map(String::as_str).unwrap_or("classes.dex");
    let bytes =
        anyandroid_apk::read_entry(std::fs::File::open(apk).unwrap(), entry, 256 << 20).unwrap();
    let dex = Dex::parse(bytes).unwrap();
    let samples: &[&[u32]] = &[&[0, 0, 0], &[1, 2, 3], &[7, 3, 5], &[100, 37, 9]];
    for def in 0..dex.class_defs.len() {
        let Ok(cd) = dex.class_data(def) else {
            continue;
        };
        let cname = dex.type_name(dex.class_defs[def].class_idx);
        for m in &cd.direct_methods {
            let Some(code) = &m.code else { continue };
            if m.access & 0x8 == 0 || code.insns.len() < 8 {
                continue;
            }
            let id = dex.methods[m.method_idx as usize];
            let name = dex.string(id.name_idx);
            if name == "<clinit>" {
                continue;
            }
            let proto = dex.proto_sig(id.proto_idx as u32).unwrap_or_default();
            let (params, ret) = proto[1..].split_once(')').unwrap();
            if !params
                .chars()
                .all(|c| matches!(c, 'I' | 'Z' | 'B' | 'S' | 'C'))
                || params.len() > 3
            {
                continue;
            }
            if !matches!(ret, "I" | "Z" | "C" | "B" | "S") {
                continue;
            }
            let mut outs = vec![];
            let mut ok = true;
            for s in samples {
                let mut vm = Vm::with_output(&dex, Box::new(std::io::sink()));
                vm.max_steps = 200_000;
                match vm.run_static(&cname, &name, &proto, &s[..params.len()]) {
                    Ok(v) => outs.push(v.unwrap_or(0) as i32),
                    Err(VmError::Uncaught { .. }) => outs.push(i32::MIN),
                    Err(_) => {
                        ok = false;
                        break;
                    }
                }
            }
            if ok {
                println!(
                    "{cname}->{name}{proto} insns={} {:?}",
                    code.insns.len(),
                    outs
                );
            }
        }
    }
}
