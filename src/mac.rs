//! Files opened from Finder. macOS does not pass them as arguments but sends an event.
use eframe::egui;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained, runtime::NSObject, sel};
use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventManager, NSNotification, NSNotificationCenter, NSString};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

static FILES: Mutex<Vec<PathBuf>> = Mutex::new(vec![]);
static CTX: OnceLock<egui::Context> = OnceLock::new();
const fn code(c: &[u8; 4]) -> u32 { u32::from_be_bytes(*c) }

define_class!(
    // Safety: NSObject has no rules for subclasses, and there is no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "HexaViewOpener"]
    struct Opener;
    impl Opener {
        // Any earlier and AppKit replaces the handler; any later and the first file is missed.
        #[unsafe(method(ready:))]
        fn ready(&self, _: &NSNotification) {
            unsafe { NSAppleEventManager::sharedAppleEventManager().setEventHandler_andSelector_forEventClass_andEventID(self, sel!(open:reply:), code(b"aevt"), code(b"odoc")) }
        }
        #[unsafe(method(open:reply:))]
        fn open(&self, event: &NSAppleEventDescriptor, _: &NSAppleEventDescriptor) {
            let Some(list) = event.paramDescriptorForKeyword(code(b"----")) else { return };
            for i in 1..=list.numberOfItems() {
                if let Some(p) = list.descriptorAtIndex(i).and_then(|d| d.fileURLValue()).and_then(|u| u.path()) { FILES.lock().unwrap().push(p.to_string().into()) }
            }
            if let Some(c) = CTX.get() { c.request_repaint() }
        }
    }
);

/// Call once, before the window is made.
pub fn listen() {
    let Some(m) = MainThreadMarker::new() else { return };
    let o: Retained<Opener> = unsafe { msg_send![Opener::alloc(m), init] };
    unsafe { NSNotificationCenter::defaultCenter().addObserver_selector_name_object(&o, sel!(ready:), Some(&NSString::from_str("NSApplicationWillFinishLaunchingNotification")), None) }
    // Neither side keeps it alive, and it is needed until the program ends.
    std::mem::forget(o);
}
/// The file asked for since the last call, if any.
pub fn opened(ctx: &egui::Context) -> Option<PathBuf> {
    CTX.get_or_init(|| ctx.clone());
    std::mem::take(&mut *FILES.lock().unwrap()).pop()
}
