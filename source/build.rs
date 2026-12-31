fn main() {
    println!("cargo:rerun-if-env-changed=ECHO_RESOURCE");
    if std::env::var("TARGET").unwrap().contains("windows") {
        if let Some(icon) = std::env::var_os("ECHO_RESOURCE") {
            println!("cargo:rerun-if-changed={}", icon.to_string_lossy());
            println!(
                "cargo:rustc-link-arg-bin=echo_dub={}",
                icon.to_string_lossy()
            );
        }
    }
}
