#![cfg_attr(all(target_os = "windows", not(test)), windows_subsystem = "windows")]

mod app;
mod core;
mod platform;
mod rendering;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(target_os = "windows")]
    if app::uses_parent_console(&args) {
        platform::launch::attach_to_parent_console();
    }
    #[cfg(target_os = "linux")]
    if !app::uses_parent_console(&args) && platform::launch::detach_from_terminal() {
        return;
    }
    if let Some(result) = app::run_update_if_requested(&args) {
        if let Err(error) = result {
            eprintln!("H5Jive update failed: {error}");
            std::process::exit(1);
        }
        return;
    }
    if args.first().is_some_and(|argument| argument == "plot") {
        if let Err(error) = app::run_plot(&args[1..]) {
            eprintln!("H5Jive plot: {}", error.message);
            std::process::exit(error.code);
        }
        return;
    }
    if let Err(error) = app::run() {
        if args
            .first()
            .is_some_and(|argument| argument == "--screenshots")
        {
            eprintln!("H5Jive screenshot failed: {error}");
        } else {
            app::report_startup_error(&*error);
        }
        std::process::exit(1);
    }
}
