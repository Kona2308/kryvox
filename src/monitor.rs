//! Echte Messwerte: CPU und Arbeitsspeicher des Systems und der eigenen Prozesse.
use std::collections::HashMap;
use std::mem::size_of;
use windows::Win32::Foundation::{CloseHandle, FILETIME};
use windows::Win32::System::ProcessStatus::{
    K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
    PROCESS_MEMORY_COUNTERS_EX2,
};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::{
    GetProcessTimes, GetSystemTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};

#[derive(Default)]
pub struct Monitor {
    sys: Option<(u64, u64)>,
    procs: HashMap<u32, u64>,
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Proc {
    /// Anteil an der gesamten CPU in Prozent.
    pub cpu: f64,
    pub mem: u64,
}

#[derive(Default, Debug)]
pub struct Sample {
    pub sys_cpu: f64,
    pub ram_total: u64,
    pub ram_used: u64,
    pub procs: HashMap<u32, Proc>,
}

fn ft(f: FILETIME) -> u64 {
    (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime)
}

impl Monitor {
    pub fn sample(&mut self, pids: &[u32]) -> Sample {
        let mut out = Sample::default();
        let (mut idle, mut kernel, mut user) = Default::default();
        let ok = unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.is_ok();
        let total = ft(kernel) + ft(user);
        let mut span = 0;
        if ok {
            if let Some((t0, i0)) = self.sys {
                span = total.saturating_sub(t0);
                let idle_d = ft(idle).saturating_sub(i0);
                if span > 0 {
                    out.sys_cpu = 100.0 * span.saturating_sub(idle_d) as f64 / span as f64;
                }
            }
            self.sys = Some((total, ft(idle)));
        }
        let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        if unsafe { GlobalMemoryStatusEx(&mut m) }.is_ok() {
            out.ram_total = m.ullTotalPhys;
            out.ram_used = m.ullTotalPhys - m.ullAvailPhys;
        }
        let mut next = HashMap::new();
        for &pid in pids {
            let Some((time, mem)) = read_proc(pid) else { continue };
            let cpu = match self.procs.get(&pid) {
                Some(&old) if span > 0 => 100.0 * time.saturating_sub(old) as f64 / span as f64,
                _ => 0.0,
            };
            next.insert(pid, time);
            out.procs.insert(pid, Proc { cpu, mem });
        }
        self.procs = next;
        out
    }
}

/// CPU-Zeit und privater Arbeitsspeicher (derselbe Wert wie im Task-Manager). Ältere
/// Windows-Versionen liefern den nicht, dann gilt der zugesicherte private Speicher.
fn read_proc(pid: u32) -> Option<(u64, u64)> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut c, mut e, mut k, mut u) = Default::default();
        let time = GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u).map(|_| ft(k) + ft(u)).unwrap_or(0);
        let mut m2 = PROCESS_MEMORY_COUNTERS_EX2::default();
        let n2 = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
        let p2 = (&mut m2 as *mut PROCESS_MEMORY_COUNTERS_EX2).cast::<PROCESS_MEMORY_COUNTERS>();
        let mem = if K32GetProcessMemoryInfo(h, p2, n2).as_bool() && m2.PrivateWorkingSetSize > 0 {
            m2.PrivateWorkingSetSize as u64
        } else {
            let mut m = PROCESS_MEMORY_COUNTERS_EX::default();
            let n = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
            let p = (&mut m as *mut PROCESS_MEMORY_COUNTERS_EX).cast::<PROCESS_MEMORY_COUNTERS>();
            if K32GetProcessMemoryInfo(h, p, n).as_bool() { m.PrivateUsage.min(m.WorkingSetSize) as u64 } else { 0 }
        };
        let _ = CloseHandle(h);
        Some((time, mem))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn own_process_is_measured() {
        let mut m = Monitor::default();
        let me = std::process::id();
        m.sample(&[me]);
        let t = std::time::Instant::now();
        let mut x = 0u64;
        while t.elapsed().as_millis() < 300 {
            x = x.wrapping_mul(31).wrapping_add(1);
        }
        std::hint::black_box(x);
        let s = m.sample(&[me]);
        let p = s.procs.get(&me).copied().unwrap_or_default();
        println!("{s:?}");
        assert!(p.cpu > 1.0 && p.mem > 500_000 && s.ram_total > s.ram_used);
    }
}
