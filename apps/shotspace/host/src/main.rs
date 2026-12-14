// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    #[cfg(target_os = "windows")]
    if shotspace_lib::runtime::relaunch_elevated_if_needed() {
        return;
    }
    shotspace_lib::run()
}
