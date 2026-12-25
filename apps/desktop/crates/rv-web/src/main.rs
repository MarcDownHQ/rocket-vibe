//! Web pages in a small window of their own, for the GPUI app, which has no
//! web view on Linux. What it is told and what it answers, one JSON object
//! per line: `rv_desktop::web_helper`. Each kind of page is a module here.

#[cfg(target_os = "linux")]
mod page;
#[cfg(target_os = "linux")]
mod player;
#[cfg(target_os = "linux")]
mod sign_in;

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    page::run()
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("rocket-vibe-web runs on Linux only.");
}
