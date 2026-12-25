//! A voice arrives in time also while the computer is busy with something
//! else, like a game.

use std::sync::Mutex;

/// The call has all of the computer's speed for as long as this is there.
/// Windows would give less of it to an app whose window is minimised or behind
/// a game: slow cores at a low clock, timers that are late, and a turn on the
/// processor only after the game had several.
pub struct FullSpeed(());

/// How many there are: a call can begin before the last one is over.
static CALLS: Mutex<usize> = Mutex::new(0);

impl FullSpeed {
    pub fn keep() -> Self {
        let mut calls = CALLS.lock().unwrap();
        *calls += 1;
        if *calls == 1 {
            system::full_speed(true);
        }
        Self(())
    }
}

impl Drop for FullSpeed {
    fn drop(&mut self) {
        let mut calls = CALLS.lock().unwrap();
        *calls -= 1;
        if *calls == 0 {
            system::full_speed(false);
        }
    }
}

/// Have the threads a voice goes through go before all others. There's little
/// for them to do, but it can't wait: when one of them does, behind a game
/// that takes every processor, the voice has a hole in it.
pub fn put_sound_first() {
    livekit::webrtc::native::sound_threads::set_start(go_first);
}

/// This thread, from now on.
pub fn go_first() {
    system::go_first();
}

#[cfg(windows)]
mod system {
    use windows_sys::Win32::System::Threading::{
        ABOVE_NORMAL_PRIORITY_CLASS, GetCurrentProcess, GetCurrentThread, GetPriorityClass, GetThreadPriority,
        NORMAL_PRIORITY_CLASS, PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION, PROCESS_POWER_THROTTLING_STATE, ProcessPowerThrottling,
        SetPriorityClass, SetProcessInformation, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
    };

    pub fn full_speed(on: bool) {
        before_games(on);
        full_clock(on);
    }

    /// Several threads encode each picture of a stream, and it's done when the
    /// last one is. When a game keeps all processors busy, one of them always
    /// waits behind it, and the stream gets small and jerky. They need too
    /// little for the game to notice that they go first.
    fn before_games(on: bool) {
        let (from, to) = match on {
            true => (NORMAL_PRIORITY_CLASS, ABOVE_NORMAL_PRIORITY_CLASS),
            false => (ABOVE_NORMAL_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS),
        };
        // SAFETY: about this very process.
        unsafe {
            // Something else was chosen in the Task Manager.
            if GetPriorityClass(GetCurrentProcess()) != from {
                return;
            }
            if SetPriorityClass(GetCurrentProcess(), to) == 0 {
                tracing::warn!("a stream may have to wait: {}", std::io::Error::last_os_error());
            }
        }
    }

    fn full_clock(on: bool) {
        // Older Windows knows only the first of the two, or neither, and then
        // it doesn't do them either.
        let speed = PROCESS_POWER_THROTTLING_EXECUTION_SPEED;
        for what in [speed | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION, speed] {
            let state = PROCESS_POWER_THROTTLING_STATE {
                Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
                // What this decides on; the rest is up to Windows.
                ControlMask: if on { what } else { 0 },
                StateMask: 0,
            };
            // SAFETY: a struct of the kind that's asked for, with its size.
            let done = unsafe {
                SetProcessInformation(
                    GetCurrentProcess(),
                    ProcessPowerThrottling,
                    (&raw const state).cast(),
                    size_of_val(&state) as u32,
                )
            };
            if done != 0 {
                return;
            }
        }
        tracing::info!("Windows may slow this call down in the background");
    }

    /// This thread. The ones that record and play have an even higher priority
    /// already, unless Windows didn't give it to them.
    pub fn go_first() {
        // SAFETY: about this very thread.
        unsafe {
            if GetThreadPriority(GetCurrentThread()) < THREAD_PRIORITY_TIME_CRITICAL
                && SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) == 0
            {
                tracing::warn!("a voice may have to wait: {}", std::io::Error::last_os_error());
            }
        }
    }
}

#[cfg(not(windows))]
mod system {
    pub fn full_speed(_on: bool) {}

    pub fn go_first() {}
}
