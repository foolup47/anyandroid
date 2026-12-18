//! The export directory of a PE image, read by the code the loader uses to answer a guest's imports from a PE shim.
//!
//! Why an example rather than a test: the reader in `crates/native/src/pe.rs` is what answers a guest's names from the shim
//! on the platform this project is for, and the row that measures it has to run on a host that has no Windows loader. So
//! this example takes a PE file, lays its sections out the way a loader maps them - `SizeOfImage` bytes, headers at 0, each
//! section at its RVA - and reads the export directory out of that buffer with the same function the Windows path calls
//! (docs/DECISIONS.md entry 529).
//!
//! What it does not measure: `LoadLibraryW`, `GetProcAddress`, and the address the host loader would give a name. Those are
//! the platform's, and the row that drives the loader prints which half ran.

fn main() {
    let mut args = std::env::args().skip(1);
    let path = match args.next() {
        Some(path) => path,
        None => {
            println!("pe exports: usage: pe_exports <image>");
            std::process::exit(2);
        }
    };
    let data = match std::fs::read(&path) {
        Ok(data) => data,
        Err(e) => {
            println!("pe exports: {path} could not be read: {e}");
            std::process::exit(2);
        }
    };
    let facts = match anyandroid_native::pe::headers(&data) {
        Ok(facts) => facts,
        Err(e) => {
            println!("pe exports: {path} is not a PE image this reader reads: {e}");
            std::process::exit(1);
        }
    };
    println!(
        "pe exports: {path} states SizeOfImage {} bytes, SizeOfHeaders {} bytes and {} section(s), and its export directory is at rva {:#x}, {} byte(s)",
        facts.size_of_image,
        facts.size_of_headers,
        facts.sections.len(),
        facts.export_rva,
        facts.export_size
    );
    let mapped = match anyandroid_native::pe::map_sections(&data) {
        Ok(mapped) => mapped,
        Err(e) => {
            println!("pe exports: {path} could not be laid out the way a loader maps it: {e}");
            std::process::exit(1);
        }
    };
    match anyandroid_native::pe::read_export_table(mapped.as_ptr() as usize, mapped.len()) {
        Ok(table) => {
            let forwarders = table.entries.iter().filter(|e| e.forwarder).count();
            println!(
                "pe exports: the directory names itself {} and lists {} name(s), {} of them addresses in this image and {} forwarders",
                table.directory_names_itself,
                table.listed,
                table.entries.len() - forwarders,
                forwarders
            );
            for entry in &table.entries {
                println!(
                    "pe exports: {} ordinal {} at rva {:#x}{}",
                    entry.name,
                    entry.ordinal,
                    entry.rva,
                    match (&entry.forwarder_to, entry.forwarder) {
                        (Some(target), _) => format!(" (a forwarder to {target})"),
                        (None, true) => " (a forwarder with no target)".to_string(),
                        (None, false) => String::new(),
                    }
                );
            }
        }
        Err(e) => {
            println!("pe exports: {path} has no export table this reader can answer from: {e}");
            std::process::exit(1);
        }
    }
}
