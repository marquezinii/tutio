//! Minimal runtime binding to the libmpv client API (`client.h`, API v2).

use std::ffi::{CStr, c_char, c_int, c_void};
use std::path::PathBuf;

use libloading::Library;

use crate::{PlayerError, PlayerEvent, Result};

#[repr(C)]
pub struct RawHandle {
    _private: [u8; 0],
}

#[derive(Clone, Copy)]
pub struct MpvHandle(pub *mut RawHandle);

#[derive(Debug, Clone, Copy)]
#[repr(i32)]
pub enum Format {
    String = 1,
    Flag = 3,
    Double = 5,
}

// Event ids from client.h.
const EVENT_NONE: c_int = 0;
const EVENT_SHUTDOWN: c_int = 1;
const EVENT_END_FILE: c_int = 7;
const EVENT_FILE_LOADED: c_int = 8;
const EVENT_SEEK: c_int = 20;
const EVENT_PLAYBACK_RESTART: c_int = 21;
const EVENT_PROPERTY_CHANGE: c_int = 22;
const EVENT_HOOK: c_int = 25;

/// The end-file reason (client.h) that comes with an error code.
const END_FILE_REASON_ERROR: c_int = 4;

#[repr(C)]
pub struct Event {
    pub event_id: c_int,
    pub error: c_int,
    pub reply_userdata: u64,
    pub data: *mut c_void,
}

#[repr(C)]
struct EventProperty {
    name: *const c_char,
    format: c_int,
    data: *mut c_void,
}

#[repr(C)]
struct EventEndFile {
    reason: c_int,
    error: c_int,
    playlist_entry_id: i64,
    playlist_insert_id: i64,
    playlist_insert_num_entries: c_int,
}

#[repr(C)]
struct EventHook {
    name: *const c_char,
    id: u64,
}

type CreateFn = unsafe extern "C" fn() -> *mut RawHandle;
type InitializeFn = unsafe extern "C" fn(*mut RawHandle) -> c_int;
type TerminateDestroyFn = unsafe extern "C" fn(*mut RawHandle);
type SetStringFn = unsafe extern "C" fn(*mut RawHandle, *const c_char, *const c_char) -> c_int;
type CommandFn = unsafe extern "C" fn(*mut RawHandle, *const *const c_char) -> c_int;
type GetStringFn = unsafe extern "C" fn(*mut RawHandle, *const c_char) -> *mut c_char;
type FreeFn = unsafe extern "C" fn(*mut c_void);
type ObserveFn = unsafe extern "C" fn(*mut RawHandle, u64, *const c_char, c_int) -> c_int;
type WaitEventFn = unsafe extern "C" fn(*mut RawHandle, f64) -> *mut Event;
type WakeupFn = unsafe extern "C" fn(*mut RawHandle);
type HookAddFn = unsafe extern "C" fn(*mut RawHandle, u64, *const c_char, c_int) -> c_int;
type HookContinueFn = unsafe extern "C" fn(*mut RawHandle, u64) -> c_int;
type ErrorStringFn = unsafe extern "C" fn(c_int) -> *const c_char;

pub struct Api {
    pub create: CreateFn,
    pub initialize: InitializeFn,
    pub terminate_destroy: TerminateDestroyFn,
    pub set_option_string: SetStringFn,
    pub set_property_string: SetStringFn,
    pub command: CommandFn,
    pub get_property_string: GetStringFn,
    pub free: FreeFn,
    pub observe_property: ObserveFn,
    pub wait_event: WaitEventFn,
    pub wakeup: WakeupFn,
    pub hook_add: HookAddFn,
    pub hook_continue: HookContinueFn,
    error_string: ErrorStringFn,
    // Keeps the function pointers above valid; must be dropped last.
    _lib: Library,
}

impl Api {
    pub fn load(candidates: &[PathBuf]) -> Result<Self> {
        for path in candidates {
            // SAFETY: loading libmpv runs its initialisers, which have no
            // preconditions beyond being loaded once per process.
            let Ok(lib) = (unsafe { Library::new(path) }) else {
                continue;
            };
            tracing::info!(path = %path.display(), "loaded libmpv");
            return Self::from_library(lib);
        }
        Err(PlayerError::LibraryMissing(
            candidates
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(", "),
        ))
    }

    fn from_library(lib: Library) -> Result<Self> {
        macro_rules! sym {
            ($name:literal) => {
                // SAFETY: the symbol type matches the libmpv client.h prototype.
                *unsafe { lib.get(concat!($name, "\0").as_bytes()) }
                    .map_err(|_| PlayerError::Symbol($name))?
            };
        }
        Ok(Self {
            create: sym!("mpv_create"),
            initialize: sym!("mpv_initialize"),
            terminate_destroy: sym!("mpv_terminate_destroy"),
            set_option_string: sym!("mpv_set_option_string"),
            set_property_string: sym!("mpv_set_property_string"),
            command: sym!("mpv_command"),
            get_property_string: sym!("mpv_get_property_string"),
            free: sym!("mpv_free"),
            observe_property: sym!("mpv_observe_property"),
            wait_event: sym!("mpv_wait_event"),
            wakeup: sym!("mpv_wakeup"),
            hook_add: sym!("mpv_hook_add"),
            hook_continue: sym!("mpv_hook_continue"),
            error_string: sym!("mpv_error_string"),
            _lib: lib,
        })
    }

    /// mpv's words for one of its error codes.
    pub fn error_text(&self, code: c_int) -> String {
        // SAFETY: mpv_error_string takes any code and returns a static, NUL-terminated string
        // (defensively guard against null on broken builds).
        let ptr = unsafe { (self.error_string)(code) };
        if ptr.is_null() {
            return format!("mpv error {code}");
        }
        unsafe { CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned()
    }
}

fn end_reason(code: c_int) -> &'static str {
    match code {
        0 => "eof",
        2 => "stop",
        3 => "quit",
        END_FILE_REASON_ERROR => "error",
        5 => "redirect",
        _ => "unknown",
    }
}

/// The id of a hook mpv waits in until it is told to go on (`mpv_hook_continue`).
pub fn hook_id(event: &Event) -> Option<u64> {
    if event.event_id != EVENT_HOOK || event.data.is_null() {
        return None;
    }
    // SAFETY: for HOOK, `data` points to an mpv_event_hook.
    Some(unsafe { &*(event.data as *const EventHook) }.id)
}

/// Whether playback is jumping somewhere else, before any sound from there.
pub fn is_seek(event: &Event) -> bool {
    event.event_id == EVENT_SEEK
}

/// Translate a raw mpv event into a [`PlayerEvent`]. Uninteresting events map to `None`.
pub fn decode_event(api: &Api, event: &Event) -> Option<PlayerEvent> {
    match event.event_id {
        EVENT_NONE => None,
        EVENT_SHUTDOWN => Some(PlayerEvent::Shutdown),
        EVENT_FILE_LOADED => Some(PlayerEvent::FileLoaded),
        EVENT_PLAYBACK_RESTART => Some(PlayerEvent::PlaybackRestart),
        EVENT_END_FILE if !event.data.is_null() => {
            // SAFETY: for END_FILE, `data` points to an mpv_event_end_file.
            let end = unsafe { &*(event.data as *const EventEndFile) };
            let error = (end.reason == END_FILE_REASON_ERROR).then(|| api.error_text(end.error));
            Some(PlayerEvent::EndFile {
                reason: end_reason(end.reason).to_owned(),
                error,
            })
        }
        EVENT_PROPERTY_CHANGE if !event.data.is_null() => {
            // SAFETY: for PROPERTY_CHANGE, `data` points to an mpv_event_property.
            let prop = unsafe { &*(event.data as *const EventProperty) };
            if prop.name.is_null() {
                return None;
            }
            // SAFETY: property names are valid NUL-terminated strings.
            let name = unsafe { CStr::from_ptr(prop.name) }
                .to_string_lossy()
                .into_owned();
            // SAFETY: `data` matches `format` per the client API contract.
            let value = unsafe { decode_value(prop.format, prop.data) };
            Some(PlayerEvent::Property { name, value })
        }
        _ => None,
    }
}

unsafe fn decode_value(format: c_int, data: *mut c_void) -> serde_json::Value {
    use serde_json::Value;
    const STRING: c_int = Format::String as c_int;
    const FLAG: c_int = Format::Flag as c_int;
    const DOUBLE: c_int = Format::Double as c_int;
    if data.is_null() {
        return Value::Null;
    }
    // SAFETY (all arms): the caller guarantees `data` points to a value of `format`.
    unsafe {
        match format {
            STRING => {
                let ptr = *(data as *const *const c_char);
                if ptr.is_null() {
                    return Value::Null;
                }
                let s = CStr::from_ptr(ptr).to_string_lossy();
                // track-list and friends arrive as JSON strings; pass structured data through.
                serde_json::from_str(&s).unwrap_or_else(|_| Value::String(s.into_owned()))
            }
            FLAG => Value::Bool(*(data as *const c_int) != 0),
            DOUBLE => serde_json::Number::from_f64(*(data as *const f64))
                .map(Value::Number)
                .unwrap_or(Value::Null),
            _ => Value::Null,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_value_handles_null_string_pointer_safely() {
        let mut null_str: *const c_char = std::ptr::null();
        let data = (&mut null_str as *mut *const c_char).cast::<c_void>();
        // SAFETY: `data` points to a `*const c_char` matching `Format::String`.
        let val = unsafe { decode_value(Format::String as c_int, data) };
        assert_eq!(val, serde_json::Value::Null);
    }

    #[test]
    fn decode_value_handles_non_finite_double_as_null() {
        let mut nan = f64::NAN;
        let data = (&mut nan as *mut f64).cast::<c_void>();
        // SAFETY: `data` points to an `f64` matching `Format::Double`.
        let val = unsafe { decode_value(Format::Double as c_int, data) };
        assert_eq!(val, serde_json::Value::Null);
    }
}
