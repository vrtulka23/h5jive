mod app;
mod core;

fn main() {
    if let Err(error) = app::run() {
        app::report_startup_error(&*error);
        std::process::exit(1);
    }
}
