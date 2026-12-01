#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(all(windows, feature = "desktop"))]
fn main() {
    if std::env::args().any(|arg| arg == "--self-test") {
        std::process::exit(shiftdrag::self_test::main());
    }
    shiftdrag::desktop::run();
}

#[cfg(not(all(windows, feature = "desktop")))]
fn main() {}
