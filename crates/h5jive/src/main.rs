mod app;
mod core;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(result) = app::run_update_if_requested(&args) {
        if let Err(error) = result {
            eprintln!("H5Jive update failed: {error}");
            std::process::exit(1);
        }
        return;
    }
    if let Err(error) = app::run() {
        app::report_startup_error(&*error);
        std::process::exit(1);
    }
}
