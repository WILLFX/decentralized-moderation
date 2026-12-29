fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(any(feature = "search", feature = "browser-check"))]
    {
        use sha2::{Digest, Sha256};
        use std::{env, fs, path::PathBuf};

        const SNAPSHOT: &str = "src/search/vocabulary/v1.json";
        const PIN: &str = "src/search/vocabulary/v1.sha256";
        println!("cargo:rerun-if-changed={SNAPSHOT}");
        println!("cargo:rerun-if-changed={PIN}");
        let data = fs::read(SNAPSHOT).expect("missing Search vocabulary");
        let expected = fs::read_to_string(PIN).expect("missing Search vocabulary pin");
        assert_eq!(
            format!("{:x}", Sha256::digest(&data)),
            expected.trim(),
            "Search vocabulary differs from the reviewed release"
        );
        // Compile the same bytes we verified, even if the source changes mid-build.
        let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
        fs::write(out.join("vocabulary.json"), data).unwrap();
    }
}
