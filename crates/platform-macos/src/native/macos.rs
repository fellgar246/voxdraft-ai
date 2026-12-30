#![allow(unsafe_code)]

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use block2::RcBlock;
use core_foundation::base::TCFType;
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::CFDictionary;
use core_foundation::string::CFString;
use objc2::msg_send;
use objc2::runtime::{AnyClass, Bool};
use objc2_app_kit::{
    NSApplicationActivationOptions, NSPasteboard, NSPasteboardTypeString, NSRunningApplication,
    NSWorkspace,
};
use objc2_foundation::NSString;
use voice_core::InsertOutcome;

use super::{FocusIds, FocusInspection, InputSink, InputStream, PrivacyPage};
use crate::probes::PromptState;

#[link(name = "AVFoundation", kind = "framework")]
extern "C" {}

const RTLD_DEFAULT: *mut c_void = -2_isize as *mut c_void;

extern "C" {
    fn dlsym(handle: *mut c_void, symbol: *const std::ffi::c_char) -> *mut c_void;
}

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

/// Opens one fixed page of System Settings. It changes no permission.
pub fn open_privacy_settings(page: PrivacyPage) -> bool {
    let url = match page {
        PrivacyPage::Microphone => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"
        }
        PrivacyPage::Accessibility => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
        }
    };
    std::process::Command::new("/usr/bin/open")
        .arg(url)
        .status()
        .is_ok_and(|status| status.success())
}

pub fn accessibility_prompt() -> PromptState {
    if unsafe { AXIsProcessTrusted() != 0 } {
        PromptState::Granted
    } else {
        PromptState::Denied
    }
}

/// macOS 27.3 renamed the page and lets the person choose which apps can be controlled.
pub fn per_app_accessibility() -> bool {
    let symbol = c"kAXTrustedCheckTargetAllApplications";
    !unsafe { dlsym(RTLD_DEFAULT, symbol.as_ptr()) }.is_null()
}

/// `AXIsProcessTrusted` is already true when one app is allowed. This asks about all of them.
pub fn controls_every_app() -> bool {
    if !per_app_accessibility() {
        return accessibility_prompt() == PromptState::Granted;
    }
    let key = CFString::from_static_string("AXTrustedCheckOptionTargetBundleIdentifier");
    let value = CFString::from_static_string("*");
    let options = CFDictionary::from_CFType_pairs(&[(key.as_CFType(), value.as_CFType())]);
    unsafe { AXIsProcessTrustedWithOptions(options.as_concrete_TypeRef()) != 0 }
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

/// Reads the app `pid`, or the app in front when none is given.
pub fn inspect_focus(trusted: bool, pid: Option<i32>) -> FocusInspection {
    let mut inspection = FocusInspection::default();
    let app = match pid {
        Some(pid) => NSRunningApplication::runningApplicationWithProcessIdentifier(pid),
        None => NSWorkspace::sharedWorkspace().frontmostApplication(),
    };
    let Some(app) = app else {
        return inspection;
    };
    inspection.bundle_id = app.bundleIdentifier().map(|value| value.to_string());
    let pid = app.processIdentifier();
    inspection.pid = pid;
    // Querying this process from the main thread deadlocks WebKit AX and
    // leaves Stop, overlay updates, and Review stuck.
    if !trusted || pid == std::process::id() as i32 {
        return inspection;
    }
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

/// Asks the app itself. `NSWorkspace` only learns of a change through the main run loop, so a
/// caller that waits on the main thread would never see it.
pub fn is_frontmost(pid: i32) -> bool {
    if pid <= 0 || pid == std::process::id() as i32 {
        return false;
    }
    let app_element = unsafe { AXUIElementCreateApplication(pid) };
    if app_element.is_null() {
        return false;
    }
    let front = copy_bool(app_element, "AXFrontmost").unwrap_or(false);
    unsafe { release(app_element) };
    front
}

pub fn restore_frontmost(pid: i32) -> bool {
    if pid <= 0 || pid == std::process::id() as i32 {
        return false;
    }
    let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(pid) else {
        return false;
    };
    app.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows)
}

/// Leaves without running the exit handlers of the linked libraries.
pub fn exit_now() -> ! {
    extern "C" {
        fn _exit(status: i32) -> !;
    }
    unsafe { _exit(0) }
}

pub fn session_locked() -> bool {
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGSessionCopyCurrentDictionary() -> core_foundation::dictionary::CFDictionaryRef;
    }
    unsafe {
        let session = CGSessionCopyCurrentDictionary();
        if session.is_null() {
            return false;
        }
        let dict = CFDictionary::<CFString, core_foundation::base::CFType>::wrap_under_create_rule(
            session,
        );
        let key = CFString::from_static_string("CGSSessionScreenIsLocked");
        dict.find(&key)
            .and_then(|value| value.downcast::<CFBoolean>())
            .is_some_and(|locked| locked == CFBoolean::true_value())
    }
}

pub fn write_pasteboard(text: &str) -> bool {
    let pasteboard = NSPasteboard::generalPasteboard();
    pasteboard.clearContents();
    let value = NSString::from_str(text);
    pasteboard.setString_forType(&value, unsafe { NSPasteboardTypeString })
}

/// Writes only into the field where the dictation started, in the app `pid`.
pub fn insert_text(pid: i32, expected: FocusIds, text: &str) -> InsertOutcome {
    if accessibility_prompt() != PromptState::Granted {
        return InsertOutcome::Refused;
    }
    let current = inspect_focus(true, Some(pid));
    if current.ids != expected || expected.field == 0 {
        return InsertOutcome::Refused;
    }
    let app_element = unsafe { AXUIElementCreateApplication(pid) };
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
        guard.configure(stream_config.sample_rate.0, stream_config.channels as u8);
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
        guard.push_i16(data);
    } else if let Ok(mut guard) = sink.lock() {
        guard.push_i16(data);
    }
}

fn push_samples(sink: &Arc<Mutex<InputSink>>, data: &[f32]) {
    if let Ok(mut guard) = sink.try_lock() {
        guard.push(data);
    } else if let Ok(mut guard) = sink.lock() {
        guard.push(data);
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
static HOTKEY_BINDING: Mutex<String> = Mutex::new(String::new());
static HOTKEY_HELD: AtomicBool = AtomicBool::new(false);
static mut HOTKEY_REF: *mut c_void = std::ptr::null_mut();
static mut CANCEL_REF: *mut c_void = std::ptr::null_mut();
static mut HANDLER_REF: *mut c_void = std::ptr::null_mut();
static mut TAP_PORT: *mut c_void = std::ptr::null_mut();
static mut TAP_SOURCE: *mut c_void = std::ptr::null_mut();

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
    fn GetEventParameter(
        event: *mut c_void,
        name: u32,
        desired_type: u32,
        actual_type: *mut u32,
        buffer_size: u32,
        actual_size: *mut u32,
        data: *mut c_void,
    ) -> i32;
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
    if crate::shortcut::key_code(binding).is_none() {
        return false;
    }
    if let Ok(mut slot) = HOTKEY_SINK.lock() {
        *slot = Some(sink);
    }
    if let Ok(mut current) = HOTKEY_BINDING.lock() {
        *current = binding.to_string();
    }
    HOTKEY_HELD.store(false, Ordering::SeqCst);
    // With per-app access macOS lists the tap as enabled but gives it no key from other apps.
    // The registered hotkey needs no access.
    if !per_app_accessibility() && start_event_tap() {
        unsafe {
            if !HOTKEY_REF.is_null() {
                let _ = UnregisterEventHotKey(HOTKEY_REF);
                HOTKEY_REF = std::ptr::null_mut();
            }
        }
        return true;
    }
    register_carbon_hotkey(binding)
}

fn register_carbon_hotkey(binding: &str) -> bool {
    let Some((code, modifiers)) = crate::shortcut::key_code(binding) else {
        return false;
    };
    unsafe {
        if !HOTKEY_REF.is_null() {
            let _ = UnregisterEventHotKey(HOTKEY_REF);
            HOTKEY_REF = std::ptr::null_mut();
        }
        if !install_hotkey_handler() {
            return false;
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
            1,
            &mut hotkey,
        );
        if status != 0 {
            return false;
        }
        HOTKEY_REF = hotkey;
    }
    true
}

fn start_event_tap() -> bool {
    unsafe {
        if !TAP_PORT.is_null() {
            CGEventTapEnable(TAP_PORT, true);
            if CGEventTapIsEnabled(TAP_PORT) {
                return true;
            }
            // The access it was created with is gone.
            CFMachPortInvalidate(TAP_PORT);
            CFRelease(TAP_SOURCE);
            CFRelease(TAP_PORT);
            TAP_SOURCE = std::ptr::null_mut();
            TAP_PORT = std::ptr::null_mut();
        }
        let mask = (1u64 << 10) | (1u64 << 11) | (1u64 << 12);
        let port = CGEventTapCreate(1, 0, 0, mask, tap_callback, std::ptr::null_mut());
        if port.is_null() {
            return false;
        }
        let source = CFMachPortCreateRunLoopSource(std::ptr::null_mut(), port, 0);
        if source.is_null() {
            CFRelease(port);
            return false;
        }
        CFRunLoopAddSource(CFRunLoopGetMain(), source, kCFRunLoopCommonModes);
        CGEventTapEnable(port, true);
        // Without access macOS can still return a port that never receives an event.
        if !CGEventTapIsEnabled(port) {
            CFMachPortInvalidate(port);
            CFRelease(source);
            CFRelease(port);
            return false;
        }
        TAP_PORT = port;
        TAP_SOURCE = source;
    }
    true
}

extern "C" fn tap_callback(
    _proxy: *mut c_void,
    event_type: u32,
    event: *mut c_void,
    _user: *mut c_void,
) -> *mut c_void {
    if event_type == 0xFFFF_FFFE || event_type == 0xFFFF_FFFF {
        unsafe {
            if !TAP_PORT.is_null() {
                CGEventTapEnable(TAP_PORT, true);
            }
        }
        return event;
    }
    let binding = HOTKEY_BINDING
        .lock()
        .ok()
        .map(|value| value.clone())
        .unwrap_or_default();
    if binding.is_empty() || event.is_null() {
        return event;
    }
    let keycode = unsafe { CGEventGetIntegerValueField(event, 9) } as u32;
    let flags = unsafe { CGEventGetFlags(event) };
    let repeat = unsafe { CGEventGetIntegerValueField(event, 8) } != 0;
    let matched = crate::shortcut::event_matches(&binding, keycode, flags);
    if event_type == 10 && matched {
        if !repeat && !HOTKEY_HELD.swap(true, Ordering::SeqCst) {
            send_hotkey(super::HotKeyEvent::Pressed);
        }
        return std::ptr::null_mut();
    }
    if HOTKEY_HELD.load(Ordering::SeqCst)
        && (event_type == 11
            && keycode
                == crate::shortcut::key_code(&binding)
                    .map(|pair| pair.0)
                    .unwrap_or(u32::MAX)
            || event_type == 12 && !modifiers_held(&binding, flags))
    {
        HOTKEY_HELD.store(false, Ordering::SeqCst);
        send_hotkey(super::HotKeyEvent::Released);
        if event_type == 11 && matched {
            return std::ptr::null_mut();
        }
    }
    event
}

fn modifiers_held(binding: &str, flags: u64) -> bool {
    let Some((_, modifiers)) = crate::shortcut::key_code(binding) else {
        return false;
    };
    let alt = flags & 0x0008_0000 != 0;
    let meta = flags & 0x0010_0000 != 0;
    let shift = flags & 0x0002_0000 != 0;
    let ctrl = flags & 0x0004_0000 != 0;
    (modifiers & 0x0800 == 0 || alt)
        && (modifiers & 0x0100 == 0 || meta)
        && (modifiers & 0x0200 == 0 || shift)
        && (modifiers & 0x1000 == 0 || ctrl)
}

fn send_hotkey(message: super::HotKeyEvent) {
    if let Ok(slot) = HOTKEY_SINK.lock() {
        if let Some(sink) = slot.as_ref() {
            let _ = sink.send(message);
        }
    }
}

pub fn set_cancel_hotkey(enabled: bool) -> bool {
    unsafe {
        if !enabled {
            if !CANCEL_REF.is_null() {
                let _ = UnregisterEventHotKey(CANCEL_REF);
                CANCEL_REF = std::ptr::null_mut();
            }
            return true;
        }
        if !CANCEL_REF.is_null() {
            return true;
        }
        if !install_hotkey_handler() {
            return false;
        }
        let id = EventHotKeyID {
            signature: u32::from_be_bytes(*b"VDFT"),
            id: 2,
        };
        let mut hotkey = std::ptr::null_mut();
        let status = RegisterEventHotKey(53, 0, id, GetApplicationEventTarget(), 0, &mut hotkey);
        if status != 0 {
            return false;
        }
        CANCEL_REF = hotkey;
    }
    true
}

fn install_hotkey_handler() -> bool {
    unsafe {
        if !HANDLER_REF.is_null() {
            return true;
        }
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
        InstallEventHandler(
            GetApplicationEventTarget(),
            hotkey_handler,
            2,
            types.as_ptr(),
            std::ptr::null_mut(),
            &raw mut HANDLER_REF,
        ) == 0
    }
}

extern "C" fn hotkey_handler(_call: *mut c_void, event: *mut c_void, _data: *mut c_void) -> i32 {
    let kind = unsafe { GetEventKind(event) };
    let mut hotkey = EventHotKeyID {
        signature: 0,
        id: 0,
    };
    let _ = unsafe {
        GetEventParameter(
            event,
            u32::from_be_bytes(*b"----"),
            u32::from_be_bytes(*b"hkid"),
            std::ptr::null_mut(),
            std::mem::size_of::<EventHotKeyID>() as u32,
            std::ptr::null_mut(),
            (&raw mut hotkey).cast(),
        )
    };
    let message = if hotkey.id == 2 {
        if kind == 6 {
            return 0;
        }
        super::HotKeyEvent::Cancelled
    } else if kind == 6 {
        super::HotKeyEvent::Released
    } else {
        super::HotKeyEvent::Pressed
    };
    send_hotkey(message);
    0
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventTapCreate(
        tap: u32,
        place: u32,
        options: u32,
        events_of_interest: u64,
        callback: extern "C" fn(*mut c_void, u32, *mut c_void, *mut c_void) -> *mut c_void,
        user_info: *mut c_void,
    ) -> *mut c_void;
    fn CGEventTapEnable(tap: *mut c_void, enable: bool);
    fn CGEventTapIsEnabled(tap: *mut c_void) -> bool;
    fn CGEventGetIntegerValueField(event: *mut c_void, field: u32) -> i64;
    fn CGEventGetFlags(event: *mut c_void) -> u64;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFMachPortCreateRunLoopSource(
        allocator: *mut c_void,
        port: *mut c_void,
        order: isize,
    ) -> *mut c_void;
    fn CFMachPortInvalidate(port: *mut c_void);
    fn CFRunLoopGetMain() -> *mut c_void;
    fn CFRunLoopAddSource(run_loop: *mut c_void, source: *mut c_void, mode: *const c_void);
    fn CFRelease(cf: *mut c_void);
    static kCFRunLoopCommonModes: *const c_void;
}
