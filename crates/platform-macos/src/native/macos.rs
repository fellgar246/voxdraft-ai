#![allow(unsafe_code)]

use std::ffi::c_void;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use block2::RcBlock;
use core_foundation::base::TCFType;
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::CFDictionary;
use core_foundation::string::CFString;
use objc2::msg_send;
use objc2::runtime::{AnyClass, Bool};
use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString, NSWorkspace};
use objc2_foundation::NSString;
use voice_core::InsertOutcome;

use super::{FocusIds, FocusInspection, InputSink, InputStream};
use crate::probes::PromptState;

#[link(name = "AVFoundation", kind = "framework")]
extern "C" {}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> u8;
    fn AXIsProcessTrustedWithOptions(options: core_foundation::dictionary::CFDictionaryRef) -> u8;
    fn AXUIElementCreateApplication(pid: i32) -> *mut c_void;
    fn AXUIElementCopyAttributeValue(
        element: *mut c_void,
        attribute: core_foundation::string::CFStringRef,
        value: *mut *mut c_void,
    ) -> i32;
    fn AXUIElementSetAttributeValue(
        element: *mut c_void,
        attribute: core_foundation::string::CFStringRef,
        value: core_foundation::base::CFTypeRef,
    ) -> i32;
    fn AXValueGetValue(value: *mut c_void, value_type: u32, value_ptr: *mut c_void) -> u8;
}

const AX_VALUE_CFRANGE: u32 = 4;

pub fn microphone_prompt() -> PromptState {
    match authorization_status() {
        3 => PromptState::Granted,
        0 => PromptState::Undetermined,
        _ => PromptState::Denied,
    }
}

pub fn request_microphone() -> PromptState {
    match microphone_prompt() {
        PromptState::Granted => PromptState::Granted,
        PromptState::Denied => PromptState::Denied,
        PromptState::Undetermined => {
            let granted = request_audio_access();
            if granted {
                PromptState::Granted
            } else {
                microphone_prompt()
            }
        }
    }
}

pub fn accessibility_prompt() -> PromptState {
    if unsafe { AXIsProcessTrusted() != 0 } {
        PromptState::Granted
    } else {
        PromptState::Denied
    }
}

pub fn request_accessibility() -> PromptState {
    if accessibility_prompt() == PromptState::Granted {
        return PromptState::Granted;
    }
    let key = CFString::from_static_string("AXTrustedCheckOptionPrompt");
    let value = CFBoolean::true_value();
    let options = CFDictionary::from_CFType_pairs(&[(key.as_CFType(), value.as_CFType())]);
    let _ = unsafe { AXIsProcessTrustedWithOptions(options.as_concrete_TypeRef()) };
    accessibility_prompt()
}

pub fn inspect_focus(trusted: bool) -> FocusInspection {
    let mut inspection = FocusInspection::default();
    let workspace = NSWorkspace::sharedWorkspace();
    let Some(app) = workspace.frontmostApplication() else {
        return inspection;
    };
    inspection.bundle_id = app.bundleIdentifier().map(|value| value.to_string());
    if !trusted {
        return inspection;
    }
    let pid = app.processIdentifier();
    let app_element = unsafe { AXUIElementCreateApplication(pid) };
    if app_element.is_null() {
        return inspection;
    }
    let window = copy_attr(app_element, "AXFocusedWindow");
    let field = copy_attr(app_element, "AXFocusedUIElement");
    inspection.ids = FocusIds {
        window: hash_ptr(window.unwrap_or(app_element)),
        field: hash_ptr(field.unwrap_or(std::ptr::null_mut())),
    };
    if let Some(field) = field {
        inspection.role = copy_string(field, "AXRole");
        inspection.subrole = copy_string(field, "AXSubrole");
        inspection.editable = copy_bool(field, "AXEditable").or(Some(true));
        inspection.selected_len = selected_len(field);
        unsafe { release(field) };
    }
    if let Some(window) = window {
        unsafe { release(window) };
    }
    unsafe { release(app_element) };
    inspection
}

pub fn write_pasteboard(text: &str) -> bool {
    let pasteboard = NSPasteboard::generalPasteboard();
    pasteboard.clearContents();
    let value = NSString::from_str(text);
    pasteboard.setString_forType(&value, unsafe { NSPasteboardTypeString })
}

pub fn insert_text(expected: FocusIds, text: &str) -> InsertOutcome {
    if accessibility_prompt() != PromptState::Granted {
        return InsertOutcome::Refused;
    }
    let current = inspect_focus(true);
    if current.ids != expected || expected.field == 0 {
        return InsertOutcome::Refused;
    }
    let workspace = NSWorkspace::sharedWorkspace();
    let Some(app) = workspace.frontmostApplication() else {
        return InsertOutcome::Unknown;
    };
    let app_element = unsafe { AXUIElementCreateApplication(app.processIdentifier()) };
    if app_element.is_null() {
        return InsertOutcome::Unknown;
    }
    let Some(field) = copy_attr(app_element, "AXFocusedUIElement") else {
        unsafe { release(app_element) };
        return InsertOutcome::Unknown;
    };
    let value = CFString::new(text);
    let attribute = CFString::from_static_string("AXSelectedText");
    let status = unsafe {
        AXUIElementSetAttributeValue(field, attribute.as_concrete_TypeRef(), value.as_CFTypeRef())
    };
    let outcome = if status != 0 {
        InsertOutcome::Unknown
    } else if copy_string(field, "AXSelectedText").as_deref() == Some(text)
        || copy_string(field, "AXValue")
            .as_deref()
            .is_some_and(|current| current.contains(text))
    {
        InsertOutcome::Written
    } else {
        InsertOutcome::Unknown
    };
    unsafe {
        release(field);
        release(app_element);
    }
    outcome
}

pub fn start_input(sink: Arc<Mutex<InputSink>>) -> Option<InputStream> {
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<bool>();
    let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();
    std::thread::Builder::new()
        .name("voxdraft-input".to_string())
        .spawn(move || {
            let stream = open_stream(sink);
            let started = stream.is_some();
            let _ = ready_tx.send(started);
            if started {
                let _ = stop_rx.recv();
            }
            drop(stream);
        })
        .ok()?;
    if ready_rx.recv_timeout(Duration::from_secs(2)).ok()? {
        Some(InputStream::new(move || {
            let _ = stop_tx.send(());
        }))
    } else {
        None
    }
}

fn open_stream(sink: Arc<Mutex<InputSink>>) -> Option<cpal::Stream> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

    let host = cpal::default_host();
    let device = host.default_input_device()?;
    let config = device.default_input_config().ok()?;
    let sample_format = config.sample_format();
    let stream_config: cpal::StreamConfig = config.clone().into();
    {
        let mut guard = sink.lock().ok()?;
        guard.rate = stream_config.sample_rate.0;
        guard.channels = stream_config.channels as u8;
        guard.limit = audio_engine::QUEUE_FRAMES.saturating_mul(guard.channels.max(1) as usize);
    }
    let err_sink = Arc::clone(&sink);
    let stream = match sample_format {
        cpal::SampleFormat::F32 => device
            .build_input_stream(
                &stream_config,
                move |data: &[f32], _| push_samples(&sink, data),
                move |_| mark_overflow(&err_sink),
                None,
            )
            .ok()?,
        cpal::SampleFormat::I16 => device
            .build_input_stream(
                &stream_config,
                move |data: &[i16], _| push_i16(&sink, data),
                move |_| mark_overflow(&err_sink),
                None,
            )
            .ok()?,
        _ => return None,
    };
    stream.play().ok()?;
    Some(stream)
}

fn push_i16(sink: &Arc<Mutex<InputSink>>, data: &[i16]) {
    if let Ok(mut guard) = sink.try_lock() {
        if guard.overflow {
            return;
        }
        if guard.frames.len().saturating_add(data.len()) > guard.limit {
            guard.overflow = true;
            guard.frames.clear();
            return;
        }
        guard
            .frames
            .extend(data.iter().map(|sample| *sample as f32 / 32768.0));
        guard.next_index = guard.next_index.saturating_add(1);
    } else if let Ok(mut guard) = sink.lock() {
        guard.overflow = true;
        guard.frames.clear();
    }
}

fn push_samples(sink: &Arc<Mutex<InputSink>>, data: &[f32]) {
    if let Ok(mut guard) = sink.try_lock() {
        guard.push(data);
    } else if let Ok(mut guard) = sink.lock() {
        guard.overflow = true;
        guard.frames.clear();
    }
}

fn mark_overflow(sink: &Arc<Mutex<InputSink>>) {
    if let Ok(mut guard) = sink.lock() {
        guard.overflow = true;
        guard.frames.clear();
    }
}

fn authorization_status() -> i64 {
    let Some(class) = AnyClass::get(c"AVCaptureDevice") else {
        return 2;
    };
    let media = NSString::from_str("soun");
    unsafe { msg_send![class, authorizationStatusForMediaType: &*media] }
}

fn request_audio_access() -> bool {
    let Some(class) = AnyClass::get(c"AVCaptureDevice") else {
        return false;
    };
    let media = NSString::from_str("soun");
    let (tx, rx) = std::sync::mpsc::channel();
    let block = RcBlock::new(move |granted: Bool| {
        let _ = tx.send(granted.as_bool());
    });
    unsafe {
        let _: () = msg_send![
            class,
            requestAccessForMediaType: &*media,
            completionHandler: &*block
        ];
    }
    rx.recv_timeout(Duration::from_secs(120)).unwrap_or(false)
}

fn copy_attr(element: *mut c_void, name: &str) -> Option<*mut c_void> {
    let attribute = CFString::new(name);
    let mut value: *mut c_void = std::ptr::null_mut();
    let status = unsafe {
        AXUIElementCopyAttributeValue(element, attribute.as_concrete_TypeRef(), &mut value)
    };
    if status == 0 && !value.is_null() {
        Some(value)
    } else {
        None
    }
}

fn copy_string(element: *mut c_void, name: &str) -> Option<String> {
    let value = copy_attr(element, name)?;
    let text = unsafe { CFString::wrap_under_create_rule(value as _) }.to_string();
    Some(text)
}

fn copy_bool(element: *mut c_void, name: &str) -> Option<bool> {
    let value = copy_attr(element, name)?;
    let flag = unsafe { CFBoolean::wrap_under_create_rule(value as _) };
    Some(bool::from(flag))
}

fn selected_len(element: *mut c_void) -> Option<u64> {
    let value = copy_attr(element, "AXSelectedTextRange")?;
    let mut range = CFRange {
        location: 0,
        length: 0,
    };
    let ok =
        unsafe { AXValueGetValue(value, AX_VALUE_CFRANGE, &mut range as *mut _ as *mut c_void) };
    unsafe { release(value) };
    if ok == 0 {
        None
    } else {
        Some(range.length.max(0) as u64)
    }
}

fn hash_ptr(ptr: *mut c_void) -> u64 {
    if ptr.is_null() {
        0
    } else {
        unsafe { core_foundation::base::CFHash(ptr as _) as u64 }
    }
}

unsafe fn release(ptr: *mut c_void) {
    if !ptr.is_null() {
        core_foundation::base::CFRelease(ptr as _);
    }
}

#[repr(C)]
struct CFRange {
    location: isize,
    length: isize,
}

static HOTKEY_SINK: Mutex<Option<std::sync::mpsc::Sender<super::HotKeyEvent>>> = Mutex::new(None);
static mut HOTKEY_REF: *mut c_void = std::ptr::null_mut();
static mut HANDLER_REF: *mut c_void = std::ptr::null_mut();

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn GetApplicationEventTarget() -> *mut c_void;
    fn InstallEventHandler(
        target: *mut c_void,
        handler: extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> i32,
        count: u32,
        types: *const EventTypeSpec,
        user_data: *mut c_void,
        out_handler: *mut *mut c_void,
    ) -> i32;
    fn RegisterEventHotKey(
        code: u32,
        modifiers: u32,
        id: EventHotKeyID,
        target: *mut c_void,
        options: u32,
        out_ref: *mut *mut c_void,
    ) -> i32;
    fn UnregisterEventHotKey(hotkey: *mut c_void) -> i32;
    fn GetEventKind(event: *mut c_void) -> u32;
}

#[repr(C)]
#[derive(Clone, Copy)]
struct EventTypeSpec {
    event_class: u32,
    event_kind: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct EventHotKeyID {
    signature: u32,
    id: u32,
}

pub fn listen_hotkey(binding: &str, sink: std::sync::mpsc::Sender<super::HotKeyEvent>) -> bool {
    let Some((code, modifiers)) = hotkey_codes(binding) else {
        return false;
    };
    if let Ok(mut slot) = HOTKEY_SINK.lock() {
        *slot = Some(sink);
    }
    unsafe {
        if !HOTKEY_REF.is_null() {
            let _ = UnregisterEventHotKey(HOTKEY_REF);
            HOTKEY_REF = std::ptr::null_mut();
        }
        if HANDLER_REF.is_null() {
            let types = [
                EventTypeSpec {
                    event_class: u32::from_be_bytes(*b"keyb"),
                    event_kind: 5,
                },
                EventTypeSpec {
                    event_class: u32::from_be_bytes(*b"keyb"),
                    event_kind: 6,
                },
            ];
            let status = InstallEventHandler(
                GetApplicationEventTarget(),
                hotkey_handler,
                2,
                types.as_ptr(),
                std::ptr::null_mut(),
                &raw mut HANDLER_REF,
            );
            if status != 0 {
                return false;
            }
        }
        let id = EventHotKeyID {
            signature: u32::from_be_bytes(*b"VDFT"),
            id: 1,
        };
        let mut hotkey = std::ptr::null_mut();
        let status = RegisterEventHotKey(
            code,
            modifiers,
            id,
            GetApplicationEventTarget(),
            0,
            &mut hotkey,
        );
        if status != 0 {
            return false;
        }
        HOTKEY_REF = hotkey;
    }
    true
}

extern "C" fn hotkey_handler(_call: *mut c_void, event: *mut c_void, _data: *mut c_void) -> i32 {
    let kind = unsafe { GetEventKind(event) };
    let message = match kind {
        6 => super::HotKeyEvent::Released,
        _ => super::HotKeyEvent::Pressed,
    };
    if let Ok(slot) = HOTKEY_SINK.lock() {
        if let Some(sink) = slot.as_ref() {
            let _ = sink.send(message);
        }
    }
    0
}

fn hotkey_codes(binding: &str) -> Option<(u32, u32)> {
    let mut modifiers = 0;
    let mut key = "";
    for part in binding.split('+') {
        match part {
            "alt" => modifiers |= 0x0800,
            "meta" => modifiers |= 0x0100,
            "shift" => modifiers |= 0x0200,
            "ctrl" => modifiers |= 0x1000,
            other => key = other,
        }
    }
    let code = match key {
        "space" => 49,
        "a" => 0,
        "d" => 2,
        "s" => 1,
        _ => return None,
    };
    Some((code, modifiers))
}
