//! The discoverability gate of the experimental integrations, kept on the
//! device: WhatsApp, Slack and Teams are server kinds of the login page behind it.

fn file() -> std::path::PathBuf {
    crate::config_dir().join("experimental-providers")
}

pub fn enabled() -> bool {
    file().exists()
}

pub fn set_enabled(value: bool) -> std::io::Result<()> {
    let file = file();
    if value {
        std::fs::create_dir_all(crate::config_dir())?;
        std::fs::write(file, "")
    } else if file.exists() {
        std::fs::remove_file(file)
    } else {
        Ok(())
    }
}
