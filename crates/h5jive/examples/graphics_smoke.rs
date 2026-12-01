//! Exercise the same native window/renderer initialization as H5Jive, then exit.
//! Linux CI runs this with WGPU_BACKEND=gl and LIBGL_ALWAYS_SOFTWARE=1 under Xvfb.
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

use dear_app::{run as run_app, AppConfig, Application, FrameContext, RenderContext, RunError};

struct GraphicsSmoke {
    recorded_frames: Arc<AtomicUsize>,
}

impl Application for GraphicsSmoke {
    fn frame(&mut self, context: &mut FrameContext<'_>) -> Result<(), RunError> {
        context.ui().window("Graphics smoke check").build(|| {
            context.ui().text("Native window and renderer initialized.");
        });
        // A later UI frame proves the previous frame completed its render path.
        if self.recorded_frames.load(Ordering::Relaxed) >= 2 {
            context.request_exit();
        }
        Ok(())
    }

    fn record_render(&mut self, _: &mut RenderContext<'_>) -> Result<(), RunError> {
        self.recorded_frames.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
}

fn main() -> Result<(), RunError> {
    let recorded_frames = Arc::new(AtomicUsize::new(0));
    let mut config = AppConfig {
        window_title: "H5Jive graphics smoke check".into(),
        window_size: (320.0, 200.0),
        restore_previous_geometry: false,
        ..Default::default()
    };
    config.wgpu.backends = config.wgpu.backends.with_env();
    run_app(
        config,
        GraphicsSmoke {
            recorded_frames: Arc::clone(&recorded_frames),
        },
    )?;
    assert!(recorded_frames.load(Ordering::Relaxed) >= 2);
    println!("Native graphics initialization and rendering passed.");
    Ok(())
}
