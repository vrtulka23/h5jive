use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct IoCounters {
    pub(super) read_bytes: u64,
    pub(super) written_bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct IoRates {
    pub(super) read_per_second: f64,
    pub(super) written_per_second: f64,
}

#[derive(Default)]
pub(super) struct ProcessIo {
    previous: Option<(Instant, IoCounters)>,
    pub(super) totals: Option<IoCounters>,
    pub(super) rates: Option<IoRates>,
}

impl ProcessIo {
    pub(super) fn sample(&mut self, now: Instant) {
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

pub(super) fn accounting_note() -> &'static str {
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

    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    #[test]
    fn current_process_has_monotonic_io_counters() {
        let first = process_io_counters().expect("current process I/O counters");
        let second = process_io_counters().expect("current process I/O counters");
        assert!(second.read_bytes >= first.read_bytes);
        assert!(second.written_bytes >= first.written_bytes);
    }
}
