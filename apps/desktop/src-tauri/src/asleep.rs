//! The computer going to sleep pauses the film (R-PLAY-20): the lid closed in the middle of an
//! episode, it would go on at wake, with its sound, behind the lock screen, and could run into the
//! next one. The page saves the place as it does on any pause, and nothing plays again by itself.
//! Locking the screen changes nothing.

use tauri::AppHandle;

/// Listens for it from here on. Tauri has no such event: Windows is asked directly.
pub fn watch(app: &AppHandle) {
    #[cfg(windows)]
    system::watch(app);
    #[cfg(not(windows))]
    let _ = app;
}

#[cfg(windows)]
mod system {
    use std::ffi::c_void;
    use std::sync::{Mutex, OnceLock};

    use tauri::{AppHandle, Manager};
    use tutio_shell::SharedPlayer;
    use tutio_shell::state::AppState;
    use windows::Win32::Foundation::{ERROR_SUCCESS, HANDLE, WIN32_ERROR};
    use windows::Win32::System::Power::{
        DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, PowerRegisterSuspendResumeNotification,
    };
    use windows::Win32::UI::WindowsAndMessaging::{DEVICE_NOTIFY_CALLBACK, PBT_APMSUSPEND};

    static APP: OnceLock<AppHandle> = OnceLock::new();

    pub fn watch(app: &AppHandle) {
        if APP.set(app.clone()).is_err() {
            return;
        }
        let answer = listen();
        if answer != ERROR_SUCCESS {
            tracing::warn!(error = answer.0, "can't hear the computer going to sleep");
        }
    }

    fn listen() -> WIN32_ERROR {
        // Read for as long as Tutio runs, which is how long it listens.
        let told = Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
            Callback: Some(on_power),
            Context: std::ptr::null_mut(),
        }));
        let mut registration = std::ptr::null_mut();
        // SAFETY: `told` is never freed, and its callback has the signature Windows asks for.
        unsafe {
            PowerRegisterSuspendResumeNotification(
                DEVICE_NOTIFY_CALLBACK,
                HANDLE(std::ptr::from_mut(told).cast()),
                &mut registration,
            )
        }
    }

    /// Runs on a thread of Windows', which waits for it before the computer sleeps.
    unsafe extern "system" fn on_power(_: *const c_void, what: u32, _: *const c_void) -> u32 {
        // No state yet: Tutio is still opening.
        if let Some(state) = APP.get().and_then(|app| app.try_state::<AppState>()) {
            pause_for(what, &state.player);
        }
        ERROR_SUCCESS.0
    }

    /// Never waits, and never builds a player: with the slot taken, one is being built and
    /// nothing plays yet.
    fn pause_for(what: u32, player: &Mutex<Option<SharedPlayer>>) {
        if what != PBT_APMSUSPEND {
            return;
        }
        if let Ok(slot) = player.try_lock()
            && let Some(player) = slot.as_ref()
            && let Err(e) = player.set_property("pause", "yes")
        {
            tracing::warn!(error = %e, "could not pause before the computer sleeps");
        }
    }

    #[cfg(test)]
    mod tests {
        use std::sync::Arc;

        use tutio_shell::{BoxFuture, Player};
        use windows::Win32::UI::WindowsAndMessaging::{
            PBT_APMPOWERSTATUSCHANGE, PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND,
        };

        use super::*;

        /// Notes what it is told.
        #[derive(Default)]
        struct Noting(Mutex<Vec<String>>);

        impl Player for Noting {
            fn set_property(&self, name: &str, value: &str) -> anyhow::Result<()> {
                self.0.lock().unwrap().push(format!("{name}={value}"));
                Ok(())
            }
            fn command(&self, args: &[&str]) -> anyhow::Result<()> {
                self.0.lock().unwrap().push(args.join(" "));
                Ok(())
            }
            fn load(&self, _: &str, _: Option<f64>) -> anyhow::Result<()> {
                Ok(())
            }
            fn get<'a>(&'a self, _: &'a str) -> BoxFuture<'a, anyhow::Result<Option<String>>> {
                Box::pin(async { Ok(None) })
            }
        }

        #[test]
        fn only_going_to_sleep_pauses_the_film_and_waking_leaves_it_paused() {
            let noting = Arc::new(Noting::default());
            let slot: Mutex<Option<SharedPlayer>> = Mutex::new(Some(noting.clone()));
            pause_for(PBT_APMPOWERSTATUSCHANGE, &slot);
            assert!(noting.0.lock().unwrap().is_empty());
            pause_for(PBT_APMSUSPEND, &slot);
            pause_for(PBT_APMRESUMEAUTOMATIC, &slot);
            pause_for(PBT_APMRESUMESUSPEND, &slot);
            assert_eq!(*noting.0.lock().unwrap(), ["pause=yes"]);
        }

        /// The rest of the way can't be tested without putting the computer to sleep.
        #[test]
        fn windows_takes_the_request() {
            assert_eq!(listen(), ERROR_SUCCESS);
        }

        #[test]
        fn sleep_waits_for_no_player() {
            pause_for(PBT_APMSUSPEND, &Mutex::new(None));
            let slot = Mutex::new(None);
            let _building = slot.lock().unwrap();
            pause_for(PBT_APMSUSPEND, &slot);
        }
    }
}
