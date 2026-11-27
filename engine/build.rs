use std::path::PathBuf;

fn main() {
    // Embed the default network (if present) into the binary.
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let net_path = std::env::var("KESTREL_NET")
        .map(PathBuf::from)
        .unwrap_or_else(|_| manifest.join("..").join("nets").join("default.knn"));
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("net.bin");
    if net_path.exists() {
        std::fs::copy(&net_path, &out).expect("copy net");
    } else {
        std::fs::write(&out, []).unwrap();
    }
    // Derive the hidden-layer size from the embedded net header so the binary always matches it.
    let hl = std::fs::read(&out)
        .ok()
        .filter(|b| b.len() >= 16 && &b[..8] == b"KSTRLNN1")
        .map(|b| u32::from_le_bytes([b[12], b[13], b[14], b[15]]) as usize)
        .unwrap_or(512);
    let hl_path = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("hl.rs");
    std::fs::write(hl_path, format!("pub const HL: usize = {hl};
")).unwrap();
    println!("cargo:rerun-if-changed={}", net_path.display());
    println!("cargo:rerun-if-env-changed=KESTREL_NET");
}
