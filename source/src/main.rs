#![cfg_attr(windows, windows_subsystem = "windows")]
fn main() {
    #[cfg(windows)]
    echo_dub::player();
    #[cfg(not(windows))]
    echo_dub::cli();
}
