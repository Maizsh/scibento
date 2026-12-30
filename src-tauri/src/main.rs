// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<_> = std::env::args_os().collect();
    if args.len() == 4 && args[1] == "--research-mcp" {
        scibento_lib::run_research_mcp(std::path::Path::new(&args[2]), &args[3].to_string_lossy());
        return;
    }
    scibento_lib::run()
}
