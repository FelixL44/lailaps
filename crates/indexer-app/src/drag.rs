//! Drags the file of a hit into another program (Mail, an upload dialog, Finder, Explorer).
//! Copy only: no target is ever offered a move, so the original stays where it is.
use std::path::Path;
use std::sync::atomic::Ordering;

use tauri::{Manager, WebviewWindow};

use crate::AppState;

/// Call on the main thread while the mouse button is down. When it is already up again, nothing
/// happens: the system would drop the file at once on whatever is under the pointer.
#[cfg(target_os = "macos")]
pub fn start(window: &WebviewWindow, path: &Path) -> Result<(), String> {
    use objc2::rc::Retained;
    use objc2::runtime::ProtocolObject;
    use objc2::{AnyThread, MainThreadMarker};
    use objc2_app_kit::{
        NSDraggingItem, NSDraggingSource, NSEvent, NSEventModifierFlags, NSEventType, NSWindow, NSWorkspace,
    };
    use objc2_foundation::{NSArray, NSPoint, NSRect, NSString, NSURL};
    use std::cell::OnceCell;
    use std::mem::ManuallyDrop;

    // One for the app's lifetime: AppKit does not document that a session keeps its source alive.
    thread_local!(static SOURCE: OnceCell<ManuallyDrop<Retained<mac::Source>>> = const { OnceCell::new() });

    let mtm = MainThreadMarker::new().ok_or("not on the main thread")?;
    if NSEvent::pressedMouseButtons() & 1 == 0 {
        return Ok(());
    }
    let ns_window = window.ns_window().map_err(|e| e.to_string())?;
    // SAFETY: the pointer is this live window's NSWindow, and we are on the main thread.
    let ns_window: &NSWindow = unsafe { &*ns_window.cast() };
    let view = ns_window.contentView().ok_or("the window has no content")?;

    let name = NSString::from_str(&path.to_string_lossy());
    let icon = NSWorkspace::sharedWorkspace().iconForFile(&name);
    let mouse = ns_window.mouseLocationOutsideOfEventStream();
    let (at, size) = (view.convertPoint_fromView(mouse, None), icon.size());
    let frame = NSRect::new(NSPoint::new(at.x - size.width / 2.0, at.y - size.height / 2.0), size);
    let url = NSURL::fileURLWithPath_isDirectory(&name, false);
    let item = NSDraggingItem::initWithPasteboardWriter(NSDraggingItem::alloc(), &ProtocolObject::from_retained(url));
    // SAFETY: an NSImage is one of the documented content types.
    unsafe { item.setDraggingFrame_contents(frame, Some(&icon)) };

    // The page noticed the drag, so the original mouse event is gone; the session needs one to start from.
    let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        NSEventType::LeftMouseDragged, mouse, NSEventModifierFlags::empty(), 0.0, ns_window.windowNumber(), None, 0, 1, 1.0,
    )
    .ok_or("no mouse event")?;

    let app = window.app_handle();
    app.state::<AppState>().dragging.store(true, Ordering::SeqCst);
    SOURCE.with(|s| {
        let source: &mac::Source = s.get_or_init(|| ManuallyDrop::new(mac::Source::new(app.clone(), mtm)));
        let source: &ProtocolObject<dyn NSDraggingSource> = ProtocolObject::from_ref(source);
        view.beginDraggingSessionWithItems_event_source(&NSArray::from_retained_slice(&[item]), &event, source);
    });
    Ok(())
}

#[cfg(target_os = "macos")]
mod mac {
    use objc2::rc::Retained;
    use objc2::runtime::{NSObject, NSObjectProtocol};
    use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{NSDragOperation, NSDraggingContext, NSDraggingSession, NSDraggingSource};
    use objc2_foundation::NSPoint;
    use tauri::AppHandle;

    define_class!(
        // SAFETY: NSObject has no subclassing requirements, and `Source` does not implement `Drop`.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "IndexerPurDragSource"]
        #[ivars = AppHandle]
        pub struct Source;

        unsafe impl NSObjectProtocol for Source {}

        unsafe impl NSDraggingSource for Source {
            #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
            fn allowed(&self, _session: &NSDraggingSession, context: NSDraggingContext) -> NSDragOperation {
                if context == NSDraggingContext::OutsideApplication { NSDragOperation::Copy } else { NSDragOperation::None }
            }

            #[unsafe(method(draggingSession:endedAtPoint:operation:))]
            fn ended(&self, _session: &NSDraggingSession, _at: NSPoint, _operation: NSDragOperation) {
                crate::drag_ended(self.ivars());
            }
        }
    );

    impl Source {
        pub fn new(app: AppHandle, mtm: MainThreadMarker) -> Retained<Self> {
            let this = Self::alloc(mtm).set_ivars(app);
            // SAFETY: plain NSObject init.
            unsafe { msg_send![super(this), init] }
        }
    }

    /// Registering the class compares both methods with AppKit's own protocol and panics on a mismatch.
    #[cfg(test)]
    #[test]
    fn appkit_accepts_the_drag_source() {
        use objc2::ClassType;
        assert_eq!(Source::class().name().to_str(), Ok("IndexerPurDragSource"));
    }
}

/// Call on the main thread while the mouse button is down; returns when the drag is over. When the
/// button is already up again, nothing happens: the system would drop the file at once on whatever
/// is under the pointer.
#[cfg(windows)]
pub fn start(window: &WebviewWindow, path: &Path) -> Result<(), String> {
    use windows::Win32::System::Ole::DROPEFFECT_COPY;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
    use windows::Win32::UI::Shell::SHDoDragDrop;

    // The physical buttons, so with swapped ones the "left" click is the right button.
    // SAFETY: no pointers involved.
    let down = [VK_LBUTTON, VK_RBUTTON].iter().any(|key| unsafe { GetAsyncKeyState(key.0.into()) } < 0);
    if !down {
        return Ok(());
    }
    let data = shell_data(path).map_err(|e| e.to_string())?;
    let app = window.app_handle();
    app.state::<AppState>().dragging.store(true, Ordering::SeqCst);
    // Without a drop source and a window, the shell brings its own cursor and picture.
    // SAFETY: `data` lives through the call; tao initialised OLE on this thread.
    let done = unsafe { SHDoDragDrop(None, &data, None, DROPEFFECT_COPY) };
    crate::drag_ended(app);
    done.map(drop).map_err(|e| e.to_string())
}

/// What Explorer itself hands out when this file is dragged.
#[cfg(windows)]
fn shell_data(path: &Path) -> windows::core::Result<windows::Win32::System::Com::IDataObject> {
    use windows::core::HSTRING;
    use windows::Win32::UI::Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName};
    // SAFETY: the string outlives the call, and the results are checked.
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
        item.BindToHandler(None, &BHID_DataObject)
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
    use windows::Win32::System::Ole::{OleInitialize, ReleaseStgMedium, CF_HDROP};
    use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

    /// The drag itself needs a mouse; this checks that the target gets exactly this one file.
    #[test]
    fn a_dragged_hit_is_a_file_for_other_programs() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Rechnung Größe 1.pdf");
        std::fs::write(&file, b"x").unwrap();
        let hit = std::fs::canonicalize(&file).unwrap(); // `\\?\C:\…`, as the daemon reports it
        let hit = indexer_os::strip_verbatim_prefix(&hit);
        let format = FORMATETC {
            cfFormat: CF_HDROP.0,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        };
        // SAFETY: `format` and `buf` outlive the calls; the medium is released once.
        let (count, name) = unsafe {
            OleInitialize(None).unwrap();
            let mut medium = shell_data(&hit).unwrap().GetData(&format).unwrap();
            let files = HDROP(medium.u.hGlobal.0);
            let mut buf = [0u16; 1024];
            let len = DragQueryFileW(files, 0, Some(&mut buf)) as usize;
            let count = DragQueryFileW(files, u32::MAX, None);
            ReleaseStgMedium(&mut medium);
            (count, String::from_utf16_lossy(&buf[..len]))
        };
        assert_eq!((count, Path::new(&name)), (1, &*hit));
    }
}
