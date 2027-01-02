//! This computer's screens: whether each takes HDR, whether Windows has it in HDR now and how
//! bright it gets (`tutio_core::hdr` says what that is worth), the rates it takes
//! (`tutio_core::rate`), and changing its HDR and its rate, as Settings › Display does.

use tauri::{AppHandle, Manager};
use tutio_shell::hdr::Screen;

/// A screen, and the name Windows knows it by, the same one every time it is plugged in there.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub path: String,
    pub screen: Screen,
    /// The rate it is at, and all it takes at its size, in Windows' whole numbers; if asked for.
    pub rate: u32,
    pub rates: Vec<u32>,
}

/// The screens in use, the one `window` is on first. Empty where nobody says. `rates`: with the ones
/// each takes, which Windows is slow to list (0.1 s for two screens).
pub fn all(window: Option<i64>, rates: bool) -> Vec<Found> {
    #[cfg(windows)]
    return system::all(window.map(|w| w as isize), rates);
    #[cfg(not(windows))]
    {
        let _ = (window, rates);
        Vec::new()
    }
}

/// As the shared app asks for them (`tutio_shell::Platform`).
pub fn screens(app: &AppHandle, rates: bool) -> Vec<Screen> {
    #[cfg(windows)]
    let window = app.get_webview_window("main").and_then(|w| w.hwnd().ok());
    #[cfg(windows)]
    let window = window.map(|w| w.0 as i64);
    #[cfg(not(windows))]
    let window = {
        let _ = app;
        None
    };
    let found = all(window, rates).into_iter();
    found.map(|found| found.screen).collect()
}

/// Whether the screen `path` is in HDR by now, and not only to be ([`Screen::on`]).
pub fn in_hdr(path: &str) -> bool {
    #[cfg(windows)]
    return system::in_hdr(path);
    #[cfg(not(windows))]
    {
        let _ = path;
        false
    }
}

/// Turns the HDR of the screen `path` on or off; whether Windows did. Takes about a second, with
/// the screen dark.
pub fn set_hdr(path: &str, on: bool) -> bool {
    #[cfg(windows)]
    return system::set_hdr(path, on);
    #[cfg(not(windows))]
    {
        let _ = (path, on);
        false
    }
}

/// Has the screen `path` at `rate`, or (`None`) at the one the person chose in Windows; whether
/// Windows did. Takes under a second, and the screen stays dark for about another. Windows undoes
/// it by itself when Tutio's process ends, however it does.
pub fn set_rate(path: &str, rate: Option<u32>) -> bool {
    #[cfg(windows)]
    return system::set_rate(path, rate);
    #[cfg(not(windows))]
    {
        let _ = (path, rate);
        false
    }
}

/// Has the mpv inside `window` read its screen's rate again: it times each frame by that, and only
/// reads it when its window opens, goes to another screen or is told of a change. Windows doesn't
/// tell a window inside another, whatever its documentation says (measured, 2027-01-01).
pub fn tell_mpv(window: Option<i64>) {
    #[cfg(windows)]
    let _ = window.map(|w| system::tell_mpv(w as isize));
    #[cfg(not(windows))]
    let _ = window;
}

#[cfg(windows)]
mod system {
    use std::collections::HashMap;

    use tutio_shell::hdr::{Screen, told_nits};
    use tutio_shell::rate;
    use windows::Win32::Devices::Display::{
        DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO,
        DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
        DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_DEVICE_INFO_SET_ADVANCED_COLOR_STATE,
        DISPLAYCONFIG_DEVICE_INFO_TYPE, DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO,
        DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE,
        DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME,
        DisplayConfigGetDeviceInfo, DisplayConfigSetDeviceInfo, GetDisplayConfigBufferSizes,
        QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
    };
    use windows::Win32::Foundation::{ERROR_SUCCESS, HWND, LPARAM, LUID, WPARAM};
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, IDXGIOutput6};
    use windows::Win32::Graphics::Gdi::{
        CDS_FULLSCREEN, CDS_TYPE, ChangeDisplaySettingsExW, DEVMODEW, DISP_CHANGE_SUCCESSFUL,
        DM_DISPLAYFREQUENCY, ENUM_CURRENT_SETTINGS, ENUM_DISPLAY_SETTINGS_FLAGS,
        ENUM_DISPLAY_SETTINGS_MODE, EnumDisplaySettingsExW, GetMonitorInfoW,
        MONITOR_DEFAULTTONEAREST, MONITORINFO, MONITORINFOEXW, MonitorFromWindow,
    };
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, PostMessageW, WM_DISPLAYCHANGE};
    use windows::core::{HSTRING, Interface, PCWSTR, w};

    use super::Found;

    /// Windows 11 24H2's own (wingdi.h), which the crate doesn't have yet. Before it, "advanced
    /// color" was one thing with HDR; since, a screen with no HDR may have it too.
    const GET_COLOR_2: DISPLAYCONFIG_DEVICE_INFO_TYPE = DISPLAYCONFIG_DEVICE_INFO_TYPE(15);
    const SET_HDR: DISPLAYCONFIG_DEVICE_INFO_TYPE = DISPLAYCONFIG_DEVICE_INFO_TYPE(16);

    /// `DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO_2`.
    #[repr(C)]
    #[derive(Default)]
    struct Color2 {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
        flags: u32,
        encoding: i32,
        bits: u32,
        /// 0: SDR, 1: wide colour, 2: HDR.
        mode: i32,
    }
    const IN_HDR: i32 = 2;

    /// `DISPLAYCONFIG_SET_HDR_STATE`.
    #[repr(C)]
    #[derive(Default)]
    struct SetHdr {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
        enable: u32,
    }

    /// Where Windows sends a picture: the side of a cable it is asked about.
    type End = (LUID, u32);

    fn header<T>(
        kind: DISPLAYCONFIG_DEVICE_INFO_TYPE,
        end: End,
    ) -> DISPLAYCONFIG_DEVICE_INFO_HEADER {
        DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: kind,
            size: size_of::<T>() as u32,
            adapterId: end.0,
            id: end.1,
        }
    }

    const OK: i32 = ERROR_SUCCESS.0 as i32;

    fn text(wide: &[u16]) -> String {
        let end = wide.iter().position(|c| *c == 0).unwrap_or(wide.len());
        String::from_utf16_lossy(&wide[..end])
    }

    /// The screens in use: where each one's picture comes from, and where it goes.
    fn paths() -> Vec<(End, End)> {
        let (mut n, mut modes) = (0, 0);
        // SAFETY: both counts outlive the call.
        if unsafe { GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut n, &mut modes) }
            != ERROR_SUCCESS
        {
            return Vec::new();
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); n as usize];
        let mut info = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
        // SAFETY: each buffer has the room its count says.
        let answer = unsafe {
            QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut n,
                paths.as_mut_ptr(),
                &mut modes,
                info.as_mut_ptr(),
                None,
            )
        };
        if answer != ERROR_SUCCESS {
            return Vec::new();
        }
        paths.truncate(n as usize);
        let ends = |p: DISPLAYCONFIG_PATH_INFO| {
            (
                (p.sourceInfo.adapterId, p.sourceInfo.id),
                (p.targetInfo.adapterId, p.targetInfo.id),
            )
        };
        paths.into_iter().map(ends).collect()
    }

    /// What the screen is called, and its path.
    fn named(target: End) -> Option<(String, String)> {
        let mut name = DISPLAYCONFIG_TARGET_DEVICE_NAME {
            header: header::<DISPLAYCONFIG_TARGET_DEVICE_NAME>(
                DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                target,
            ),
            ..Default::default()
        };
        // SAFETY: the header says what follows it, and how long it is.
        let answer = unsafe { DisplayConfigGetDeviceInfo(&mut name.header) };
        (answer == OK).then(|| {
            (
                text(&name.monitorFriendlyDeviceName),
                text(&name.monitorDevicePath),
            )
        })
    }

    /// `\\.\DISPLAY1`: how the window's side and DXGI call it.
    fn display(source: End) -> String {
        let mut name = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
            header: header::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>(
                DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                source,
            ),
            ..Default::default()
        };
        // SAFETY: as above.
        unsafe { DisplayConfigGetDeviceInfo(&mut name.header) };
        text(&name.viewGdiDeviceName)
    }

    /// Before 24H2, and after it: whether the screen takes HDR, and whether it is on.
    fn old_hdr(flags: u32) -> (bool, bool) {
        let bit = |n: u32| flags & (1 << n) != 0;
        // Wide colour enforced: managed colours on a screen with no HDR. Force-disabled: a policy.
        let hdr = bit(0) && !bit(2) && !bit(3);
        (hdr, hdr && bit(1))
    }

    /// The person's choice counts as on, in HDR by now or not (Windows may wait for the charger):
    /// it is theirs, and there is nothing for Tutio to turn on.
    fn new_hdr(flags: u32, mode: i32) -> (bool, bool) {
        let bit = |n: u32| flags & (1 << n) != 0;
        (bit(4) && !bit(3), bit(5) || mode == IN_HDR)
    }

    fn color_2(target: End) -> Option<Color2> {
        let mut color = Color2 {
            header: header::<Color2>(GET_COLOR_2, target),
            ..Default::default()
        };
        // SAFETY: as above; a Windows that doesn't know it refuses it.
        let answer = unsafe { DisplayConfigGetDeviceInfo(&mut color.header) };
        (answer == OK).then_some(color)
    }

    fn hdr(target: End) -> (bool, bool) {
        if let Some(color) = color_2(target) {
            return new_hdr(color.flags, color.mode);
        }
        let mut color = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO {
            header: header::<DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO>(
                DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO,
                target,
            ),
            ..Default::default()
        };
        // SAFETY: as above, and every bit of the union is a number.
        unsafe {
            match DisplayConfigGetDeviceInfo(&mut color.header) == OK {
                true => old_hdr(color.Anonymous.value),
                false => (false, false),
            }
        }
    }

    /// How bright each display gets, by its name. From Windows' HDR calibration where somebody did
    /// it, else from what the screen says of itself.
    fn brightness() -> HashMap<String, f64> {
        let mut found = HashMap::new();
        // SAFETY: plain calls on interfaces that count their own references.
        unsafe {
            let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else {
                return found;
            };
            for a in 0.. {
                let Ok(adapter) = factory.EnumAdapters1(a) else {
                    break;
                };
                for o in 0.. {
                    let Ok(output) = adapter.EnumOutputs(o) else {
                        break;
                    };
                    let desc = output.cast::<IDXGIOutput6>().and_then(|o| o.GetDesc1());
                    if let Ok(d) = desc
                        && let Some(nits) = told_nits(
                            d.MaxLuminance.into(),
                            d.MaxFullFrameLuminance.into(),
                            d.MinLuminance.into(),
                        )
                    {
                        found.insert(text(&d.DeviceName), nits);
                    }
                }
            }
        }
        found
    }

    /// The display `window` is on, or is nearest to.
    fn under(window: isize) -> Option<String> {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        // SAFETY: Windows checks the window, and `cbSize` says which of the two structs this is.
        let answer = unsafe {
            let monitor = MonitorFromWindow(HWND(window as *mut _), MONITOR_DEFAULTTONEAREST);
            GetMonitorInfoW(monitor, (&raw mut info).cast::<MONITORINFO>())
        };
        answer.as_bool().then(|| text(&info.szDevice))
    }

    fn mode(display: &str, which: ENUM_DISPLAY_SETTINGS_MODE) -> Option<DEVMODEW> {
        let mut mode = DEVMODEW {
            dmSize: size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        let flags = ENUM_DISPLAY_SETTINGS_FLAGS::default();
        // SAFETY: `dmSize` says which version of the struct this is.
        let answer =
            unsafe { EnumDisplaySettingsExW(&HSTRING::from(display), which, &mut mode, flags) };
        answer.as_bool().then_some(mode)
    }

    /// The display's rate, and all it takes with everything else as it is.
    fn rates(display: &str) -> (u32, Vec<u32>) {
        let Some(now) = mode(display, ENUM_CURRENT_SETTINGS) else {
            return (0, Vec::new());
        };
        // SAFETY: every bit of the union is a number.
        let picture = |m: &DEVMODEW| unsafe {
            let interlaced = m.Anonymous2.dmDisplayFlags;
            (m.dmPelsWidth, m.dmPelsHeight, m.dmBitsPerPel, interlaced)
        };
        let mut rates: Vec<u32> = (0..)
            .map_while(|n| mode(display, ENUM_DISPLAY_SETTINGS_MODE(n)))
            .filter(|m| picture(m) == picture(&now))
            .map(|m| m.dmDisplayFrequency)
            .collect();
        rates.sort_unstable();
        rates.dedup();
        (now.dmDisplayFrequency, rates)
    }

    pub fn set_rate(path: &str, rate: Option<u32>) -> bool {
        let here = |(_, target): &&(End, End)| named(*target).is_some_and(|(_, p)| p == path);
        let paths = paths();
        let Some((source, _)) = paths.iter().find(here) else {
            // One that is gone has nothing to undo: back, Windows sets it up as the person has it.
            // With none at all, it may be Windows that didn't answer.
            return rate.is_none() && !paths.is_empty();
        };
        let wanted = DEVMODEW {
            dmSize: size_of::<DEVMODEW>() as u16,
            dmFields: DM_DISPLAYFREQUENCY,
            dmDisplayFrequency: rate.unwrap_or_default(),
            ..Default::default()
        };
        // Temporary: never written down as the person's choice, and undone as the process ends.
        // With no mode at all, it is the one that is written down.
        let (mode, kind) = match rate {
            Some(_) => (Some(&raw const wanted), CDS_FULLSCREEN),
            None => (None, CDS_TYPE::default()),
        };
        let display = HSTRING::from(display(*source));
        // SAFETY: the mode outlives the call, and says which of its fields count.
        let answer = unsafe { ChangeDisplaySettingsExW(&display, mode, None, kind, None) };
        if answer != DISP_CHANGE_SUCCESSFUL {
            tracing::warn!(
                error = answer.0,
                rate,
                "Windows didn't change the screen's rate"
            );
        }
        answer == DISP_CHANGE_SUCCESSFUL
    }

    pub fn tell_mpv(window: isize) -> windows::core::Result<()> {
        // SAFETY: Windows checks both windows, and the message points to nothing.
        unsafe {
            let inside = Some(HWND(window as *mut _));
            let mpv = FindWindowExW(inside, None, w!("mpv"), PCWSTR::null())?;
            PostMessageW(Some(mpv), WM_DISPLAYCHANGE, WPARAM(0), LPARAM(0))
        }
    }

    pub fn all(window: Option<isize>, with_rates: bool) -> Vec<Found> {
        let here = window.and_then(under);
        let bright = brightness();
        let mut found: Vec<(bool, Found)> = paths()
            .into_iter()
            .filter_map(|(source, target)| {
                let (name, path) = named(target)?;
                let (hdr, on) = hdr(target);
                let display = display(source);
                let (rate, rates) = if with_rates {
                    rates(&display)
                } else {
                    Default::default()
                };
                let screen = Screen {
                    adapts: rate::helps(rate, &rates),
                    ..Screen::new(name, hdr, on, bright.get(&display).copied())
                };
                let found = Found {
                    path,
                    screen,
                    rate,
                    rates,
                };
                Some((here.as_ref() == Some(&display), found))
            })
            .collect();
        found.sort_by_key(|(here, _)| !here);
        found.into_iter().map(|(_, screen)| screen).collect()
    }

    fn at(path: &str) -> Option<End> {
        let is = |target: &End| named(*target).is_some_and(|(_, p)| p == path);
        paths().into_iter().map(|(_, t)| t).find(is)
    }

    pub fn in_hdr(path: &str) -> bool {
        at(path).is_some_and(|target| match color_2(target) {
            Some(color) => color.mode == IN_HDR,
            None => hdr(target).1,
        })
    }

    pub fn set_hdr(path: &str, on: bool) -> bool {
        let Some(target) = at(path) else {
            return false;
        };
        // SAFETY: each header says what follows it, and how long it is.
        let answer = unsafe {
            if color_2(target).is_some() {
                let state = SetHdr {
                    header: header::<SetHdr>(SET_HDR, target),
                    enable: on.into(),
                };
                DisplayConfigSetDeviceInfo(&state.header)
            } else {
                let mut state = DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE {
                    header: header::<DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE>(
                        DISPLAYCONFIG_DEVICE_INFO_SET_ADVANCED_COLOR_STATE,
                        target,
                    ),
                    ..Default::default()
                };
                state.Anonymous.value = on.into();
                DisplayConfigSetDeviceInfo(&state.header)
            }
        };
        if answer != OK {
            tracing::warn!(error = answer, on, "Windows didn't change the screen's HDR");
        }
        answer == OK
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Two screens of one computer (Windows 11, 2027-01-01): one that takes HDR, and one that
        /// only has its colours managed, which the older question takes for the same thing.
        #[test]
        fn hdr_is_told_from_managed_colours() {
            assert_eq!(new_hdr(0b0101_0001, 0), (true, false));
            assert_eq!(new_hdr(0b0100_0101, 0), (false, false));
            assert_eq!(new_hdr(0b0111_0011, 2), (true, true));
            // Wanted, and not in HDR yet.
            assert_eq!(new_hdr(0b0111_0001, 0), (true, true));
            assert_eq!(old_hdr(0b001), (true, false));
            assert_eq!(old_hdr(0b101), (false, false));
            assert_eq!(old_hdr(0b011), (true, true));
            // A policy, or the battery, keeps it off.
            assert_eq!(new_hdr(0b0001_1001, 0), (false, false));
            assert_eq!(old_hdr(0b1001), (false, false));
        }

        /// Whatever screens this computer has, or none: each with its own path, asked and nothing
        /// changed.
        #[test]
        fn the_screens_of_this_computer_are_read() {
            let found = all(None, true);
            for f in &found {
                println!("{f:?}");
                assert!(!f.path.is_empty());
                assert!(f.screen.nits.is_none_or(|n| n > 0.0));
                assert!(f.screen.hdr || !f.screen.on);
                assert!(
                    f.rates.contains(&f.rate),
                    "the one it is at is one it takes"
                );
            }
            assert!(!set_hdr("no such screen", true));
            assert!(!set_rate("no such screen", Some(24)));
            // One that isn't among the others is gone; with no others, nobody knows.
            assert_eq!(set_rate("no such screen", None), !found.is_empty());
        }

        /// In the libmpv the app ships, and in a window nobody sees.
        #[test]
        fn mpv_reads_its_screen_again_when_told() {
            use std::time::{Duration, Instant};
            use tutio_player::{Player, PlayerOptions};
            use windows::Win32::UI::WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, DispatchMessageW, MSG, PM_REMOVE, PeekMessageW,
                WS_OVERLAPPED,
            };
            let dir = std::env::temp_dir().join(format!("tutio-mpv-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let log = dir.join("log.txt");
            // Windows draws it by itself: CI has no graphics card.
            let told = format!("log-file=\"{}\"\nao=null\nd3d11-warp=yes\n", log.display());
            std::fs::write(dir.join("mpv.conf"), told.replace('\\', "/")).unwrap();
            // SAFETY: a plain window of Windows' own class, destroyed below by this same thread.
            let window = unsafe {
                CreateWindowExW(
                    Default::default(),
                    w!("STATIC"),
                    None,
                    WS_OVERLAPPED,
                    0,
                    0,
                    64,
                    48,
                    None,
                    None,
                    None,
                    None,
                )
            }
            .unwrap();
            let here = window.0 as isize;
            let dll = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("lib/libmpv-2.dll");
            let options = PlayerOptions {
                wid: Some(here as i64),
                config_dir: Some(dir.clone()),
                ..Default::default()
            };
            let player = Player::new(&[dll], options, |_| {}).unwrap();
            player
                .load("av://lavfi:testsrc=size=64x48:rate=10", None)
                .unwrap();
            // mpv's window talks to the one it is in, which has to answer meanwhile.
            let reads = |want: usize| {
                let until = Instant::now() + Duration::from_secs(20);
                loop {
                    let mut msg = MSG::default();
                    // SAFETY: the message outlives both calls.
                    while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
                        unsafe { DispatchMessageW(&msg) };
                    }
                    let log = std::fs::read_to_string(&log).unwrap_or_default();
                    let did = log.matches("DPI detected").count();
                    if did >= want || Instant::now() > until {
                        return did;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
            };
            let (opened, told) = (reads(1), tell_mpv(here));
            let again = reads(opened + 1);
            drop(player);
            // SAFETY: made above, by this thread.
            unsafe { DestroyWindow(window) }.unwrap();
            let _ = std::fs::remove_dir_all(&dir);
            assert!(told.is_ok(), "{told:?}");
            assert_eq!((opened, again), (1, 2));
        }

        /// The rate itself, on a real screen: only on the one that is named, since it goes dark.
        #[test]
        #[ignore = "a screen goes dark: TUTIO_RATE_SCREEN=<its name>"]
        fn a_screen_goes_to_a_films_rate_and_back() {
            let Ok(name) = std::env::var("TUTIO_RATE_SCREEN") else {
                return;
            };
            let found = || all(None, true).into_iter().find(|f| f.screen.name == name);
            let before = found().expect("the screen named");
            let film = rate::best(23.976, before.rate, &before.rates).expect("a better rate");
            let did = set_rate(&before.path, Some(film));
            let during = found();
            std::thread::sleep(std::time::Duration::from_secs(4));
            // Before any check: whatever happened, it goes back.
            let back = set_rate(&before.path, None);
            println!("{} -> {film}: {did}, and back: {back}", before.rate);
            assert!(did && back);
            assert_eq!(during.expect("still there").rate, film);
            assert_eq!(found(), Some(before));
        }

        /// The switch itself, on a real screen: only on the one that is named, since it goes dark.
        #[test]
        #[ignore = "a screen goes dark: TUTIO_HDR_SCREEN=<its name>"]
        fn a_screen_goes_to_hdr_and_back() {
            use std::time::{Duration, Instant};
            let Ok(name) = std::env::var("TUTIO_HDR_SCREEN") else {
                return;
            };
            let found = || all(None, true).into_iter().find(|f| f.screen.name == name);
            let before = found().expect("the screen named");
            assert!(before.screen.hdr && !before.screen.on, "{before:?}");
            // How long Windows takes to answer, and the screen to be as asked.
            let turn = |on: bool| {
                let asked = Instant::now();
                let did = set_hdr(&before.path, on);
                let answered = asked.elapsed();
                let is =
                    || in_hdr(&before.path) == on && found().is_some_and(|f| f.screen.on == on);
                while !is() && asked.elapsed() < Duration::from_secs(5) {
                    std::thread::sleep(Duration::from_millis(50));
                }
                println!(
                    "on: {on}, answered: {did} in {answered:?}, seen: {} in {:?}",
                    is(),
                    asked.elapsed()
                );
                did && is()
            };
            let on = turn(true);
            println!("{:?}", found());
            std::thread::sleep(Duration::from_secs(6));
            // Before any check: whatever happened, it goes back.
            let off = turn(false);
            println!("{:?}", found());
            assert!(on && off);
        }
    }
}
