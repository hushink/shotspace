// 防止在 Windows 发布版中额外弹出控制台窗口，请勿删除！！
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    keygen_lib::run()
}
