#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let arguments: Vec<String> = std::env::args().collect();
    if let Some(supervision) = mccsjs_launcher_lib::supervisor_args(&arguments) {
        mccsjs_launcher_lib::supervise(supervision)
    }

    mccsjs_launcher_lib::run()
}
