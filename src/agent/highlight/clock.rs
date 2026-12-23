//! The clock a highlight job runs by: how long ago it began, and how much
//! processor time its thread has used (`agents-code-highlighting`, design
//! decision 5). The one place that asks the system for a thread's time
//! (`ports R4`); what is made of it is `cache.rs`'s, which takes it as a
//! value ([`Clock`]).

use std::time::{Duration, Instant};

use super::cache::Clock;

/// The clock of the thread that made it: it is not `Send`, since another
/// thread's processor time says nothing about this one's.
pub struct ThreadClock {
    began: Instant,
    /// The thread's processor time when the clock began; `None` where the
    /// system doesn't say.
    worked: Option<Duration>,
    this_thread: std::marker::PhantomData<*const ()>,
}

impl ThreadClock {
    pub fn start() -> Self {
        Self { began: Instant::now(), worked: thread_time(), this_thread: std::marker::PhantomData }
    }
}

impl Clock for ThreadClock {
    fn elapsed(&self) -> Duration {
        self.began.elapsed()
    }

    /// Never more than the time that passed: Windows counts a thread's time
    /// in ticks of about 16 ms, so a job of less may read as a whole one. The
    /// time that passed stands in where the system says nothing.
    fn worked(&self) -> Duration {
        let elapsed = self.elapsed();
        match (self.worked, thread_time()) {
            (Some(began), Some(now)) => now.saturating_sub(began).min(elapsed),
            (Some(_) | None, _) => elapsed,
        }
    }
}

/// The processor time this thread has used, in its own code and the system's
/// for it.
#[cfg(unix)]
fn thread_time() -> Option<Duration> {
    let mut time = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: the call writes the one `timespec` it is given, which outlives it.
    let done = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &raw mut time) };
    if done != 0 {
        return None;
    }
    Some(Duration::new(u64::try_from(time.tv_sec).ok()?, u32::try_from(time.tv_nsec).ok()?))
}

/// The processor time this thread has used, in its own code and the system's
/// for it.
#[cfg(windows)]
fn thread_time() -> Option<Duration> {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::{GetCurrentThread, GetThreadTimes};

    let mut times = [FILETIME::default(); 4];
    let [created, exited, kernel, user] = &mut times;
    // SAFETY: the handle is this thread's own pseudo-handle, which needs no
    // closing, and the call writes the four values it is given.
    unsafe { GetThreadTimes(GetCurrentThread(), created, exited, kernel, user) }.ok()?;
    // Each is a count of 100 ns.
    let count = |time: FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
    Some(Duration::from_nanos(count(times[2]).saturating_add(count(times[3])).saturating_mul(100)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The system says how much a thread worked, it never goes back, and it
    /// is never more than the time that passed.
    #[test]
    fn a_threads_own_time_grows_with_its_work_and_stays_under_the_time_that_passed() {
        assert!(thread_time().is_some(), "this system says a thread's time");
        let clock = ThreadClock::start();
        let mut last = Duration::ZERO;
        let mut sum = 0u64;
        // Until the coarsest clock has moved: what ends this is work done.
        while last.is_zero() {
            for n in 0..1_000_000u64 {
                sum = std::hint::black_box(sum.wrapping_mul(31).wrapping_add(n));
            }
            let worked = clock.worked();
            assert!(worked >= last && worked <= clock.elapsed());
            last = worked;
        }
    }

    /// A thread that only waits has worked for next to none of the time that
    /// passed: the difference between a busy machine and a costly text.
    #[test]
    fn a_thread_that_waits_for_another_does_not_work_meanwhile() {
        let clock = ThreadClock::start();
        let other = std::thread::spawn(|| {
            let clock = ThreadClock::start();
            let mut sum = 0u64;
            while clock.worked() < Duration::from_millis(100) {
                sum = std::hint::black_box(sum.wrapping_mul(31).wrapping_add(1));
            }
            clock.worked()
        });
        let theirs = other.join().unwrap();
        assert!(clock.elapsed() >= theirs);
        assert!(clock.worked() < theirs, "{:?} of {:?}", clock.worked(), clock.elapsed());
    }
}
