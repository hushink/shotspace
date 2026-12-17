// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    #[cfg(target_os = "windows")]
    std::panic::set_hook(Box::new(|info| {
        use std::io::Write;

        let path = std::env::temp_dir().join("shotspace-startup-error.log");
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            let _ = writeln!(file, "{info}");
        }
    }));

    #[cfg(target_os = "windows")]
    if shotspace_lib::runtime::relaunch_elevated_if_needed() {
        return;
    }
    shotspace_lib::run()
}
