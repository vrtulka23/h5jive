//! Native process counters and hidden subprocess invocation.

use std::process::Command;
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct IoCounters {
    pub(crate) read_bytes: u64,
    pub(crate) written_bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct IoRates {
    pub(crate) read_per_second: f64,
    pub(crate) written_per_second: f64,
}

#[derive(Default)]
pub(crate) struct ProcessIo {
    previous: Option<(Instant, IoCounters)>,
    pub(crate) totals: Option<IoCounters>,
    pub(crate) rates: Option<IoRates>,
}

impl ProcessIo {
    pub(crate) fn sample(&mut self, now: Instant) {
        self.record(now, process_io_counters());
    }

    fn record(&mut self, now: Instant, counters: Option<IoCounters>) {
        self.totals = counters;
        self.rates = self
            .previous
            .zip(counters)
            .and_then(|((previous_at, previous), current)| {
                let seconds = now.checked_duration_since(previous_at)?.as_secs_f64();
                if seconds == 0.0 {
                    return None;
                }
                Some(IoRates {
                    read_per_second: current.read_bytes.checked_sub(previous.read_bytes)? as f64
                        / seconds,
                    written_per_second: current.written_bytes.checked_sub(previous.written_bytes)?
                        as f64
                        / seconds,
                })
            });
        // A failed sample or reset starts a fresh baseline rather than reporting
        // a spike, stale activity, or a zero that could be mistaken for idle I/O.
        self.previous = counters.map(|counters| (now, counters));
    }
}

pub(crate) fn accounting_note() -> &'static str {
    #[cfg(target_os = "linux")]
    {
        "Process I/O: syscall bytes, including cached I/O and monitoring reads; not physical disk activity."
    }
    #[cfg(target_os = "macos")]
    {
        "Process I/O: storage bytes attributed by macOS; cached reads may show no activity."
    }
    #[cfg(target_os = "windows")]
    {
        "Process I/O: Windows read/write transfer bytes, including file, network, and device I/O."
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        "Process I/O counters are unavailable on this platform."
    }
}

#[cfg(target_os = "linux")]
fn process_io_counters() -> Option<IoCounters> {
    // rchar/wchar include cached reads and writes, unlike read_bytes/write_bytes.
    // See https://www.kernel.org/doc/html/latest/filesystems/proc.html#proc-pid-io-display-the-io-accounting-fields
    parse_linux_io(&std::fs::read_to_string("/proc/self/io").ok()?)
}

#[cfg(any(target_os = "linux", test))]
fn parse_linux_io(text: &str) -> Option<IoCounters> {
    let mut read_bytes = None;
    let mut written_bytes = None;
    for line in text.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        match key {
            "rchar" => read_bytes = Some(value.trim().parse().ok()?),
            "wchar" => written_bytes = Some(value.trim().parse().ok()?),
            _ => {}
        }
    }
    Some(IoCounters {
        read_bytes: read_bytes?,
        written_bytes: written_bytes?,
    })
}

#[cfg(target_os = "macos")]
fn process_io_counters() -> Option<IoCounters> {
    let mut info = std::mem::MaybeUninit::<libc::rusage_info_v2>::zeroed();
    // SAFETY: RUSAGE_INFO_V2 writes a rusage_info_v2 buffer for the current PID.
    // The historical C signature takes rusage_info_t* (void**) but writes the
    // structure directly into this buffer, as declared in libproc.h.
    let result = unsafe {
        libc::proc_pid_rusage(
            libc::getpid(),
            libc::RUSAGE_INFO_V2,
            info.as_mut_ptr().cast(),
        )
    };
    if result != 0 {
        return None;
    }
    // SAFETY: A successful proc_pid_rusage call initialized this structure.
    let info = unsafe { info.assume_init() };
    Some(IoCounters {
        read_bytes: info.ri_diskio_bytesread,
        written_bytes: info.ri_diskio_byteswritten,
    })
}

#[cfg(target_os = "windows")]
fn process_io_counters() -> Option<IoCounters> {
    use std::ffi::c_void;

    // Matches IO_COUNTERS in winnt.h; the first three fields are operation counts.
    // https://learn.microsoft.com/windows/win32/api/winnt/ns-winnt-io_counters
    #[repr(C)]
    struct NativeIoCounters {
        read_operations: u64,
        write_operations: u64,
        other_operations: u64,
        read_transfer: u64,
        write_transfer: u64,
        other_transfer: u64,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn GetProcessIoCounters(process: *mut c_void, counters: *mut NativeIoCounters) -> i32;
    }
    let mut counters = std::mem::MaybeUninit::<NativeIoCounters>::zeroed();
    // SAFETY: The current-process pseudo handle is valid, and the output buffer
    // has the exact size and layout of IO_COUNTERS.
    let ok = unsafe { GetProcessIoCounters(GetCurrentProcess(), counters.as_mut_ptr()) };
    if ok == 0 {
        return None;
    }
    // SAFETY: GetProcessIoCounters succeeded and initialized the buffer.
    let counters = unsafe { counters.assume_init() };
    Some(IoCounters {
        read_bytes: counters.read_transfer,
        written_bytes: counters.write_transfer,
    })
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn process_io_counters() -> Option<IoCounters> {
    None
}

#[cfg(target_os = "linux")]
pub(crate) fn resident_memory_bytes() -> Option<u64> {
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
pub(crate) fn resident_memory_bytes() -> Option<u64> {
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
pub(crate) fn resident_memory_bytes() -> Option<u64> {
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
pub(crate) fn resident_memory_bytes() -> Option<u64> {
    None
}

pub(crate) fn curl_command() -> Command {
    #[cfg(target_os = "windows")]
    let program = "curl.exe";
    #[cfg(not(target_os = "windows"))]
    let program = "curl";
    let command = Command::new(program);
    #[cfg(target_os = "windows")]
    let mut command = command;
    #[cfg(target_os = "windows")]
    configure_hidden(&mut command);
    command
}

#[cfg(target_os = "windows")]
pub(crate) fn configure_hidden(command: &mut Command) {
    use std::os::windows::process::CommandExt;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

pub(crate) fn null_device() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "NUL"
    }
    #[cfg(not(target_os = "windows"))]
    {
        "/dev/null"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn rates_use_counter_deltas_over_the_actual_sample_interval() {
        let mut io = ProcessIo::default();
        let start = Instant::now();
        let first = IoCounters {
            read_bytes: 4096,
            written_bytes: 2048,
        };
        io.record(start, Some(first));
        assert_eq!(io.rates, None);
        assert_eq!(io.totals, Some(first));
        let second = IoCounters {
            read_bytes: 10240,
            written_bytes: 4096,
        };
        io.record(start + Duration::from_secs(2), Some(second));
        assert_eq!(
            io.rates,
            Some(IoRates {
                read_per_second: 3072.0,
                written_per_second: 1024.0
            })
        );
        assert_eq!(io.totals, Some(second));
        io.record(start + Duration::from_secs(3), Some(second));
        assert_eq!(
            io.rates,
            Some(IoRates {
                read_per_second: 0.0,
                written_per_second: 0.0
            })
        );
    }

    #[test]
    fn missing_or_reset_counters_do_not_produce_spikes_or_false_zeroes() {
        let mut io = ProcessIo::default();
        let start = Instant::now();
        let counters = IoCounters {
            read_bytes: 500,
            written_bytes: 400,
        };
        io.record(start, Some(counters));
        io.record(start + Duration::from_secs(1), None);
        assert_eq!(io.totals, None);
        assert_eq!(io.rates, None);
        io.record(start + Duration::from_secs(2), Some(counters));
        assert_eq!(io.rates, None);
        let reset = IoCounters {
            read_bytes: 10,
            written_bytes: 20,
        };
        io.record(start + Duration::from_secs(3), Some(reset));
        assert_eq!(io.rates, None);
        io.record(start + Duration::from_secs(3), Some(reset));
        assert_eq!(io.rates, None);
        io.record(start + Duration::from_secs(4), Some(counters));
        assert_eq!(
            io.rates,
            Some(IoRates {
                read_per_second: 490.0,
                written_per_second: 380.0
            })
        );
    }

    #[test]
    fn linux_parser_uses_logical_io_and_handles_unavailable_fields() {
        let counters =
            parse_linux_io("rchar: 8192\nwchar: 2048\nsyscr: 10\nread_bytes: 0\nwrite_bytes: 0\n")
                .unwrap();
        assert_eq!(
            counters,
            IoCounters {
                read_bytes: 8192,
                written_bytes: 2048
            }
        );
        assert_eq!(parse_linux_io("rchar: 8192\n"), None);
        assert_eq!(parse_linux_io("rchar: invalid\nwchar: 2048\n"), None);
    }

    #[test]
    fn current_process_reports_resident_memory() {
        assert!(resident_memory_bytes().is_some_and(|bytes| bytes > 0));
    }

    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    #[test]
    fn current_process_has_monotonic_io_counters() {
        let first = process_io_counters().expect("current process I/O counters");
        let second = process_io_counters().expect("current process I/O counters");
        assert!(second.read_bytes >= first.read_bytes);
        assert!(second.written_bytes >= first.written_bytes);
    }
}
