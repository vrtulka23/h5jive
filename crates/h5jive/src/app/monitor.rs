use std::time::{Duration, Instant};

use super::{show_plain_tip_with, wgpu, DrawListMut, Palette, Ui};

mod process_io;
use process_io::ProcessIo;

const SAMPLE_INTERVAL: Duration = Duration::from_secs(1);

pub(super) struct ResourceMonitor {
    sampled_at: Instant,
    resident_bytes: Option<u64>,
    process_io: ProcessIo,
    ui_millis: Option<f64>,
    frames_per_second: Option<f64>,
    ui_time_sum: Duration,
    ui_frames: u32,
    selected_raw_bytes: Option<u128>,
    requested_backends: wgpu::Backends,
    graphics_settings: String,
    adapter: Option<wgpu::AdapterInfo>,
}

impl ResourceMonitor {
    pub(super) fn new() -> Self {
        Self {
            sampled_at: Instant::now() - SAMPLE_INTERVAL,
            resident_bytes: None,
            process_io: ProcessIo::default(),
            ui_millis: None,
            frames_per_second: None,
            ui_time_sum: Duration::ZERO,
            ui_frames: 0,
            selected_raw_bytes: None,
            requested_backends: wgpu::Backends::empty(),
            graphics_settings: String::new(),
            adapter: None,
        }
    }

    pub(super) fn sample(&mut self) {
        self.sample_at(Instant::now());
    }

    fn sample_at(&mut self, now: Instant) {
        let interval = now.duration_since(self.sampled_at);
        if interval < SAMPLE_INTERVAL {
            return;
        }
        self.sampled_at = now;
        self.resident_bytes = resident_memory_bytes();
        self.process_io.sample(now);
        if self.ui_frames > 0 {
            self.ui_millis = Some(self.ui_time_sum.as_secs_f64() * 1000.0 / self.ui_frames as f64);
            // Count frames over wall-clock time, including rendering and idle waits.
            // The reciprocal of UI build time would greatly overstate the framerate.
            self.frames_per_second = Some(self.ui_frames as f64 / interval.as_secs_f64());
        }
        self.ui_time_sum = Duration::ZERO;
        self.ui_frames = 0;
    }

    pub(super) fn record_ui_time(&mut self, elapsed: Duration) {
        self.ui_time_sum += elapsed;
        self.ui_frames += 1;
    }

    pub(super) fn next_sample_at(&self) -> Instant {
        self.sampled_at + SAMPLE_INTERVAL
    }

    pub(super) fn set_selected_raw_bytes(&mut self, bytes: Option<u128>) {
        self.selected_raw_bytes = bytes;
    }

    pub(super) fn configure_graphics(&mut self, backends: wgpu::Backends, settings: String) {
        self.requested_backends = backends;
        self.graphics_settings = settings;
    }

    pub(super) fn set_graphics_adapter(&mut self, adapter: wgpu::AdapterInfo) {
        self.adapter = Some(adapter);
    }

    fn metrics(&self, display: Option<&str>) -> Vec<(StatIcon, String)> {
        let mut metrics = Vec::new();
        if let Some(bytes) = self.selected_raw_bytes {
            metrics.push((StatIcon::Raw, format_bytes(bytes)));
        }
        let ram = self
            .resident_bytes
            .map(|bytes| format_bytes(bytes as u128))
            .unwrap_or_else(|| "—".into());
        let ui = self
            .ui_millis
            .map(|ms| format!("{ms:.1} ms"))
            .unwrap_or_else(|| "—".into());
        let fps = self
            .frames_per_second
            .map(|fps| format!("{fps:.1}"))
            .unwrap_or_else(|| "—".into());
        metrics.extend([
            (StatIcon::Memory, ram),
            (StatIcon::Io, self.io_label()),
            (StatIcon::Ui, ui),
            (StatIcon::Framerate, fps),
        ]);
        if let Some(adapter) = &self.adapter {
            let software = if adapter.device_type == wgpu::DeviceType::Cpu {
                " (CPU)"
            } else {
                ""
            };
            metrics.push((
                StatIcon::Graphics,
                format!("{}{software}", backend_name(adapter.backend)),
            ));
        }
        if let Some(display) = display {
            metrics.push((StatIcon::Window, display.into()));
        }
        metrics
    }

    fn io_label(&self) -> String {
        self.process_io
            .rates
            .map(|rates| {
                format!(
                    "R {} W {}",
                    format_io_rate(rates.read_per_second),
                    format_io_rate(rates.written_per_second)
                )
            })
            .unwrap_or_else(|| "R — W —".into())
    }

    /// Keep a compact strip at the right edge; all metrics remain in its tooltip
    /// when a narrow window cannot fit every value beside the menus.
    pub(super) fn draw(&self, ui: &Ui, palette: &Palette, display: Option<&str>) {
        let metrics = self.metrics(display);
        let mut visible = metrics.clone();
        let icon_size = ui.text_line_height();
        let icon_gap = 5.0;
        let metric_gap = 14.0;
        let width = |items: &[(StatIcon, String)]| {
            items
                .iter()
                .map(|(_, value)| icon_size + icon_gap + ui.calc_text_size(value)[0])
                .sum::<f32>()
                + metric_gap * items.len().saturating_sub(1) as f32
        };
        let right = ui.window_size()[0] - ui.clone_style().window_padding()[0];
        let available = right - ui.cursor_pos_x() - 16.0;
        for optional in [
            StatIcon::Raw,
            StatIcon::Window,
            StatIcon::Ui,
            StatIcon::Io,
            StatIcon::Memory,
        ] {
            if width(&visible) <= available {
                break;
            }
            visible.retain(|(icon, _)| *icon != optional);
        }
        let width = width(&visible);
        if width > available {
            return;
        }
        ui.set_cursor_pos_x(right - width);
        // Draw-list text bypasses ImGui's usual text baseline padding.
        // Center the whole strip within the menu bar, including its hover area.
        ui.set_cursor_pos_y((ui.window_size()[1] - icon_size).max(0.0) * 0.5);
        let origin = ui.cursor_screen_pos();
        ui.dummy([width, icon_size]);
        let hovered = ui.is_item_hovered();
        {
            let draw = ui.get_window_draw_list();
            let mut x = origin[0];
            for (icon, value) in &visible {
                draw_stat_icon(&draw, *icon, [x, origin[1]], icon_size, palette.muted);
                x += icon_size + icon_gap;
                draw.add_text([x, origin[1]], palette.muted, value);
                x += ui.calc_text_size(value)[0] + metric_gap;
            }
        }
        if hovered {
            show_plain_tip_with(ui, || {
                for (icon, value) in &metrics {
                    let origin = ui.cursor_screen_pos();
                    ui.dummy([icon_size, icon_size]);
                    {
                        let draw = ui.get_window_draw_list();
                        draw_stat_icon(&draw, *icon, origin, icon_size, palette.accent);
                    }
                    ui.same_line();
                    if *icon == StatIcon::Io {
                        let totals = self
                            .process_io
                            .totals
                            .map(|totals| {
                                format!(
                                    "R {} W {}",
                                    format_bytes(totals.read_bytes as u128),
                                    format_bytes(totals.written_bytes as u128)
                                )
                            })
                            .unwrap_or_else(|| "unavailable".into());
                        ui.text(format!(
                            "{}: {value}. Totals since launch: {totals}.",
                            icon.title()
                        ));
                    } else {
                        ui.text(format!("{}: {value}. {}", icon.title(), icon.explanation()));
                    }
                }
                ui.spacing();
                ui.text(process_io::accounting_note());
                if let Some(adapter) = &self.adapter {
                    ui.spacing();
                    ui.text(format!(
                        "Adapter: {} ({:?})",
                        adapter.name, adapter.device_type
                    ));
                    ui.text(format!(
                        "Used backend: {}. Unused requested backends: {}.",
                        backend_name(adapter.backend),
                        backend_names(self.requested_backends - adapter.backend.into()),
                    ));
                    ui.text(
                        "Unused means not selected; it does not prove a backend is unavailable.",
                    );
                }
                if !self.graphics_settings.is_empty() {
                    ui.spacing();
                    ui.text(&self.graphics_settings);
                }
            });
        }
    }
}

fn backend_name(backend: wgpu::Backend) -> &'static str {
    match backend {
        wgpu::Backend::Noop => "Noop",
        wgpu::Backend::Vulkan => "Vulkan",
        wgpu::Backend::Metal => "Metal",
        wgpu::Backend::Dx12 => "DX12",
        wgpu::Backend::Gl => "OpenGL",
        wgpu::Backend::BrowserWebGpu => "WebGPU",
    }
}

fn backend_names(backends: wgpu::Backends) -> String {
    let names: Vec<_> = wgpu::Backend::ALL
        .into_iter()
        .filter(|backend| backends.contains((*backend).into()))
        .map(backend_name)
        .collect();
    if names.is_empty() {
        "none".into()
    } else {
        names.join(", ")
    }
}

pub(super) fn graphics_settings_status(
    backend: Option<wgpu::Backends>,
    forwarded_backend: wgpu::Backends,
    forwarded_x11: bool,
    environment_override: bool,
    gl_retry: bool,
) -> String {
    if environment_override {
        let source = if gl_retry {
            "automatic OpenGL startup retry"
        } else {
            "environment override"
        };
        return format!(
            "WGPU_BACKEND: used ({source}).\n\
             viewer.graphics.backend: unused (overridden by WGPU_BACKEND).\n\
             viewer.graphics.forwarded_x11_backend: unused (overridden by WGPU_BACKEND)."
        );
    }
    let (backend_status, forwarded_status) = if let Some(backend) = backend {
        (
            backend_names(backend),
            "unused (explicit graphics.backend)".into(),
        )
    } else if forwarded_x11 {
        (
            "auto, SSH X11 forwarding".into(),
            format!("used ({})", backend_names(forwarded_backend)),
        )
    } else {
        (
            "auto, platform defaults".into(),
            "unused (not forwarded X11 on Linux)".into(),
        )
    };
    format!(
        "viewer.graphics.backend: used ({backend_status}).\n\
         viewer.graphics.forwarded_x11_backend: {forwarded_status}."
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StatIcon {
    Raw,
    Memory,
    Io,
    Ui,
    Framerate,
    Graphics,
    Window,
}

impl StatIcon {
    fn title(self) -> &'static str {
        match self {
            Self::Raw => "Dataset size",
            Self::Memory => "RAM",
            Self::Io => "Process I/O",
            Self::Ui => "UI time",
            Self::Framerate => "Framerate",
            Self::Graphics => "Graphics",
            Self::Window => "Window system",
        }
    }

    fn explanation(self) -> &'static str {
        match self {
            Self::Raw => "Uncompressed data size, not measured memory use.",
            Self::Memory => "Resident CPU memory of the whole H5Jive process.",
            Self::Io => "Read/write throughput sampled once per second from OS counters.",
            Self::Ui => "Average UI build time over the last sample; excludes GPU rendering.",
            Self::Framerate => {
                "UI frames per second over the last sample, including rendering and idle waits."
            }
            Self::Graphics => "Actual rendering backend; CPU means software rendering.",
            Self::Window => "WindowServer is macOS; XWayland is X11 within Wayland.",
        }
    }
}

/// Vector icons avoid depending on platform emoji or font glyph coverage.
fn draw_stat_icon(
    draw: &DrawListMut<'_>,
    icon: StatIcon,
    origin: [f32; 2],
    size: f32,
    color: [f32; 4],
) {
    let p = |x: f32, y: f32| [origin[0] + x * size, origin[1] + y * size];
    let line = |a: (f32, f32), b: (f32, f32)| {
        draw.add_line(p(a.0, a.1), p(b.0, b.1), color)
            .thickness(1.2)
            .build();
    };
    match icon {
        StatIcon::Raw => {
            for (a, b) in [
                ((0.15, 0.3), (0.5, 0.1)),
                ((0.5, 0.1), (0.85, 0.3)),
                ((0.85, 0.3), (0.5, 0.5)),
                ((0.5, 0.5), (0.15, 0.3)),
                ((0.15, 0.3), (0.15, 0.7)),
                ((0.85, 0.3), (0.85, 0.7)),
                ((0.5, 0.5), (0.5, 0.9)),
                ((0.15, 0.7), (0.5, 0.9)),
                ((0.5, 0.9), (0.85, 0.7)),
            ] {
                line(a, b);
            }
        }
        StatIcon::Memory => {
            draw.add_rect(p(0.08, 0.22), p(0.92, 0.72), color).build();
            for x in [0.25, 0.5, 0.75] {
                draw.add_rect(p(x - 0.07, 0.35), p(x + 0.07, 0.57), color)
                    .filled(true)
                    .build();
                line((x, 0.72), (x, 0.9));
            }
        }
        StatIcon::Ui => {
            draw.add_circle(p(0.5, 0.58), size * 0.32, color)
                .thickness(1.2)
                .build();
            line((0.5, 0.58), (0.5, 0.35));
            line((0.5, 0.58), (0.68, 0.65));
            line((0.5, 0.1), (0.5, 0.25));
            line((0.34, 0.1), (0.66, 0.1));
        }
        StatIcon::Io => {
            draw.add_rect(p(0.1, 0.12), p(0.9, 0.88), color)
                .rounding(1.0)
                .build();
            line((0.1, 0.62), (0.9, 0.62));
            line((0.34, 0.24), (0.34, 0.52));
            line((0.22, 0.4), (0.34, 0.52));
            line((0.46, 0.4), (0.34, 0.52));
            line((0.66, 0.52), (0.66, 0.24));
            line((0.54, 0.36), (0.66, 0.24));
            line((0.78, 0.36), (0.66, 0.24));
            draw.add_circle(p(0.73, 0.75), size * 0.04, color)
                .filled(true)
                .build();
        }
        StatIcon::Framerate => {
            for (x, y) in [(0.15, 0.62), (0.42, 0.4), (0.69, 0.15)] {
                draw.add_rect(p(x, y), p(x + 0.16, 0.85), color)
                    .filled(true)
                    .build();
            }
        }
        StatIcon::Graphics => {
            draw.add_rect(p(0.15, 0.22), p(0.92, 0.75), color).build();
            draw.add_circle(p(0.62, 0.48), size * 0.17, color).build();
            line((0.62, 0.31), (0.62, 0.65));
            line((0.45, 0.48), (0.79, 0.48));
            line((0.08, 0.1), (0.08, 0.9));
            line((0.3, 0.82), (0.7, 0.82));
        }
        StatIcon::Window => {
            draw.add_rect(p(0.08, 0.12), p(0.92, 0.88), color)
                .rounding(1.0)
                .build();
            line((0.08, 0.35), (0.92, 0.35));
            for x in [0.23, 0.37] {
                draw.add_circle(p(x, 0.24), size * 0.035, color)
                    .filled(true)
                    .build();
            }
        }
    }
}

fn format_bytes(bytes: u128) -> String {
    let value = bytes as f64;
    if bytes >= 1 << 30 {
        format!("{:.1} GiB", value / (1_u128 << 30) as f64)
    } else if bytes >= 1 << 20 {
        format!("{:.0} MiB", value / (1_u128 << 20) as f64)
    } else if bytes >= 1 << 10 {
        format!("{:.0} KiB", value / (1_u128 << 10) as f64)
    } else {
        format!("{bytes} B")
    }
}

fn format_io_rate(bytes_per_second: f64) -> String {
    for (unit, divisor) in [
        ("GiB/s", 1_u64 << 30),
        ("MiB/s", 1 << 20),
        ("KiB/s", 1 << 10),
    ] {
        if bytes_per_second >= divisor as f64 {
            return format!("{:.1} {unit}", bytes_per_second / divisor as f64);
        }
    }
    format!("{bytes_per_second:.0} B/s")
}

#[cfg(target_os = "linux")]
fn resident_memory_bytes() -> Option<u64> {
    std::fs::read_to_string("/proc/self/status")
        .ok()?
        .lines()
        .find_map(|line| {
            line.strip_prefix("VmRSS:")?
                .split_whitespace()
                .next()?
                .parse::<u64>()
                .ok()?
                .checked_mul(1024)
        })
}

#[cfg(target_os = "macos")]
fn resident_memory_bytes() -> Option<u64> {
    let mut info = std::mem::MaybeUninit::<libc::proc_taskinfo>::zeroed();
    let size = std::mem::size_of::<libc::proc_taskinfo>();
    // SAFETY: The buffer has the size and layout requested by PROC_PIDTASKINFO.
    let written = unsafe {
        libc::proc_pidinfo(
            libc::getpid(),
            libc::PROC_PIDTASKINFO,
            0,
            info.as_mut_ptr().cast(),
            size as i32,
        )
    };
    (written == size as i32).then(|| unsafe { info.assume_init().pti_resident_size })
}

#[cfg(target_os = "windows")]
fn resident_memory_bytes() -> Option<u64> {
    use std::ffi::c_void;
    #[repr(C)]
    struct ProcessMemoryCounters {
        size: u32,
        page_faults: u32,
        peak_working_set: usize,
        working_set: usize,
        peak_paged_pool: usize,
        paged_pool: usize,
        peak_nonpaged_pool: usize,
        nonpaged_pool: usize,
        pagefile: usize,
        peak_pagefile: usize,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn K32GetProcessMemoryInfo(
            process: *mut c_void,
            counters: *mut ProcessMemoryCounters,
            size: u32,
        ) -> i32;
    }
    let mut counters = ProcessMemoryCounters {
        size: std::mem::size_of::<ProcessMemoryCounters>() as u32,
        page_faults: 0,
        peak_working_set: 0,
        working_set: 0,
        peak_paged_pool: 0,
        paged_pool: 0,
        peak_nonpaged_pool: 0,
        nonpaged_pool: 0,
        pagefile: 0,
        peak_pagefile: 0,
    };
    // SAFETY: The buffer is initialized with the required size and layout.
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.size) };
    (ok != 0).then_some(counters.working_set as u64)
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn resident_memory_bytes() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_process_reports_resident_memory() {
        assert!(super::resident_memory_bytes().is_some_and(|bytes| bytes > 0));
    }

    #[test]
    fn framerate_uses_elapsed_time_including_idle_waits() {
        let mut monitor = ResourceMonitor::new();
        let start = Instant::now();
        monitor.sample_at(start);
        assert_eq!(monitor.frames_per_second, None);
        for _ in 0..120 {
            monitor.record_ui_time(Duration::from_micros(500));
        }
        monitor.sample_at(start + Duration::from_secs(2));
        assert_eq!(monitor.frames_per_second, Some(60.0));
        assert_eq!(monitor.ui_millis, Some(0.5));

        monitor.record_ui_time(Duration::from_millis(2));
        monitor.sample_at(start + Duration::from_millis(2500));
        assert_eq!(monitor.frames_per_second, Some(60.0));
        monitor.sample_at(start + Duration::from_secs(4));
        assert_eq!(monitor.frames_per_second, Some(0.5));
        assert_eq!(monitor.ui_millis, Some(2.0));
    }

    #[test]
    fn graphics_status_distinguishes_requested_backends_and_overrides() {
        let candidates = wgpu::Backends::VULKAN | wgpu::Backends::GL;
        let unused = candidates - wgpu::Backend::Gl.into();
        assert_eq!(backend_names(unused), "Vulkan");
        assert_eq!(backend_names(wgpu::Backends::empty()), "none");

        let forwarded = graphics_settings_status(None, candidates, true, false, false);
        assert!(forwarded.contains("backend: used (auto, SSH X11 forwarding)"));
        assert!(forwarded.contains("forwarded_x11_backend: used (Vulkan, OpenGL)"));

        let explicit =
            graphics_settings_status(Some(wgpu::Backends::GL), candidates, true, false, false);
        assert!(explicit.contains("backend: used (OpenGL)"));
        assert!(explicit.contains("forwarded_x11_backend: unused (explicit graphics.backend)"));

        let native = graphics_settings_status(None, candidates, false, false, false);
        assert!(native.contains("forwarded_x11_backend: unused (not forwarded X11 on Linux)"));
        let overridden =
            graphics_settings_status(Some(wgpu::Backends::GL), candidates, true, true, false);
        assert!(overridden.contains("WGPU_BACKEND: used (environment override)"));
        assert!(overridden.contains("backend: unused (overridden by WGPU_BACKEND)"));
        let retried = graphics_settings_status(None, candidates, true, true, true);
        assert!(retried.contains("automatic OpenGL startup retry"));
    }
}
