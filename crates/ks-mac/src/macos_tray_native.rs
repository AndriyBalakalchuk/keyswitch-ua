//! macOS menu bar item (`NSStatusItem`): left-click opens Settings, right-click opens a minimal menu.
#![cfg_attr(target_os = "macos", expect(unsafe_code, reason = "calls into the macOS system libraries"))]

#[cfg(target_os = "macos")]
pub use native::StatusItem;

#[cfg(target_os = "macos")]
mod native {
    use std::ffi::c_void;
    use std::sync::{Arc, Mutex, OnceLock};

    use ks_cast::To as _;
    use ks_ui::tray_model::{MenuEntry, TrayAction, TrayState, menu_entries};
    use objc2::runtime::{AnyClass, AnyObject, ClassBuilder, Sel};
    use objc2::{class, msg_send, sel};

    use crate::macos_objc::{Id, string};
    use crate::settings_window::Size;

    const VARIABLE_STATUS_ITEM_LENGTH: f64 = -1.0;
    const ACTIVATION_POLICY_ACCESSORY: isize = 1;
    const CONTROL_STATE_ON: isize = 1;
    const CONTROL_STATE_OFF: isize = 0;
    // NSEventMaskLeftMouseUp (1 << 2) | NSEventMaskRightMouseUp (1 << 4)
    const CLICK_MASK: usize = (1 << 2) | (1 << 4);
    const EVENT_TYPE_RIGHT_MOUSE_UP: usize = 4;
    const IMAGE_LEFT: usize = 2;
    /// The menu bar icon: 18 points, drawn at 36 pixels for Retina screens. A template image: macOS tints it to match a
    /// light or dark menu bar. `packaging/icons/make-icons.sh` draws it from `resources/keyswitch-tray.svg`.
    const TRAY_ICON_PNG: &[u8] = include_bytes!("../resources/tray@2x.png");
    const TRAY_ICON_POINTS: f64 = 18.0;

    type Handler = Arc<dyn Fn(TrayAction) + Send + Sync>;

    struct Shared {
        item: usize,
        menu: usize,
        target: usize,
        state: TrayState,
        entries: Vec<MenuEntry>,
        handler: Option<Handler>,
    }

    static SHARED: OnceLock<Mutex<Shared>> = OnceLock::new();

    fn shared() -> &'static Mutex<Shared> {
        SHARED.get_or_init(|| Mutex::new(Shared {
            item: 0,
            menu: 0,
            target: 0,
            state: TrayState::default(),
            entries: Vec::new(),
            handler: None,
        }))
    }

    fn locked() -> std::sync::MutexGuard<'static, Shared> {
        shared().lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    extern "C-unwind" fn status_button_clicked(_this: &AnyObject, _selector: Sel, _sender: *mut AnyObject) {
        let is_right_click = objc2::rc::autoreleasepool(|_| {
            // SAFETY: messages to NSApplication on the main thread.
            unsafe {
                let app: Id = msg_send![class!(NSApplication), sharedApplication];
                let event: Id = msg_send![app, currentEvent];
                if event.is_null() {
                    return false;
                }
                let kind: usize = msg_send![event, type];
                kind == EVENT_TYPE_RIGHT_MOUSE_UP
            }
        });
        if is_right_click {
            rebuild_menu();
            let (item, menu) = {
                let guard = locked();
                (guard.item.pointer_mut::<AnyObject>(), guard.menu.pointer_mut::<AnyObject>())
            };
            if !item.is_null() && !menu.is_null() {
                objc2::rc::autoreleasepool(|_| {
                    // SAFETY: shows the context menu anchored to the status item, then clears it so left-click stays direct.
                    unsafe {
                        let _: () = msg_send![item, setMenu: menu];
                        let button: Id = msg_send![item, button];
                        if !button.is_null() {
                            let _: () = msg_send![button, performClick: std::ptr::null_mut::<AnyObject>()];
                        }
                        let _: () = msg_send![item, setMenu: std::ptr::null_mut::<AnyObject>()];
                    }
                });
            }
            return;
        }
        let handler = locked().handler.clone();
        if let Some(handler) = handler {
            handler(TrayAction::ShowSettings);
        }
    }

    extern "C-unwind" fn menu_item_chosen(_this: &AnyObject, _selector: Sel, sender: *mut AnyObject) {
        // SAFETY: sender is the menu item AppKit passes during this call.
        let index: isize = unsafe { msg_send![sender, tag] };
        let (action, handler) = {
            let guard = locked();
            (
                usize::try_from(index).ok().and_then(|i| guard.entries.get(i)).and_then(|e| e.action),
                guard.handler.clone(),
            )
        };
        if let (Some(action), Some(handler)) = (action, handler) {
            handler(action);
        }
    }

    fn rebuild_menu() {
        let mut guard = locked();
        let entries = menu_entries(&guard.state);
        let (menu, target) = (guard.menu.pointer_mut::<AnyObject>(), guard.target.pointer_mut::<AnyObject>());
        if menu.is_null() {
            return;
        }
        objc2::rc::autoreleasepool(|_| {
            // SAFETY: messages on main thread to owned NSMenu.
            unsafe {
                let _: () = msg_send![menu, removeAllItems];
                for (index, entry) in entries.iter().enumerate() {
                    if entry.separator {
                        let sep: Id = msg_send![class!(NSMenuItem), separatorItem];
                        let _: () = msg_send![menu, addItem: sep];
                        continue;
                    }
                    let action: Option<Sel> = entry.action.map(|_| sel!(keySwitchMenuItem:));
                    let allocated: Id = msg_send![class!(NSMenuItem), alloc];
                    let item: Id = msg_send![allocated, initWithTitle: string(&entry.label), action: action, keyEquivalent: string("")];
                    let _: () = msg_send![item, setTarget: target];
                    let _: () = msg_send![item, setTag: index.bits::<isize>()];
                    let _: () = msg_send![item, setEnabled: entry.enabled && entry.action.is_some()];
                    if let Some(checked) = entry.checked {
                        let _: () = msg_send![item, setState: if checked { CONTROL_STATE_ON } else { CONTROL_STATE_OFF }];
                    }
                    let _: () = msg_send![menu, addItem: item];
                    let _: () = msg_send![item, release];
                }
            }
        });
        guard.entries = entries;
    }

    /// The menu bar icon as an `NSImage`, or null when AppKit cannot read it (the item then shows the layout code alone).
    fn tray_icon() -> Id {
        // SAFETY: NSData copies the bytes; the image is configured before AppKit sees it, on the main thread.
        unsafe {
            let data: Id = msg_send![class!(NSData), dataWithBytes: TRAY_ICON_PNG.as_ptr().cast::<c_void>(), length: TRAY_ICON_PNG.len()];
            let allocated: Id = msg_send![class!(NSImage), alloc];
            let image: Id = msg_send![allocated, initWithData: data];
            if image.is_null() {
                return image;
            }
            let _: () = msg_send![image, setSize: Size { width: TRAY_ICON_POINTS, height: TRAY_ICON_POINTS }];
            let _: () = msg_send![image, setTemplate: true];
            image
        }
    }

    pub struct StatusItem;

    impl StatusItem {
        pub fn start(handler: Handler, state: TrayState) -> Result<StatusItem, String> {
            objc2::rc::autoreleasepool(|_| {
                let target_class = if let Some(registered) = AnyClass::get(c"KeySwitchUAMenuTarget") {
                    registered
                } else {
                    let mut builder = ClassBuilder::new(c"KeySwitchUAMenuTarget", class!(NSObject))
                        .ok_or("Failed to register macOS menu target class")?;
                    // SAFETY: signatures match Objective-C selectors.
                    unsafe {
                        builder.add_method(sel!(keySwitchStatusClicked:), {
                            let method: extern "C-unwind" fn(_, _, _) = status_button_clicked;
                            method
                        });
                        builder.add_method(sel!(keySwitchMenuItem:), {
                            let method: extern "C-unwind" fn(_, _, _) = menu_item_chosen;
                            method
                        });
                    }
                    builder.register()
                };
                // SAFETY: AppKit messages on main thread.
                unsafe {
                    let application: Id = msg_send![class!(NSApplication), sharedApplication];
                    let _: bool = msg_send![application, setActivationPolicy: ACTIVATION_POLICY_ACCESSORY];
                    let bar: Id = msg_send![class!(NSStatusBar), systemStatusBar];
                    let item: Id = msg_send![bar, statusItemWithLength: VARIABLE_STATUS_ITEM_LENGTH];
                    if item.is_null() {
                        return Err("macOS did not provide a menu bar item".to_owned());
                    }
                    let item: Id = msg_send![item, retain];
                    let allocated: Id = msg_send![target_class, alloc];
                    let target: Id = msg_send![allocated, init];
                    let allocated: Id = msg_send![class!(NSMenu), alloc];
                    let menu: Id = msg_send![allocated, init];
                    let _: () = msg_send![menu, setAutoenablesItems: false];
                    let button: Id = msg_send![item, button];
                    if !button.is_null() {
                        let _: () = msg_send![button, setTarget: target];
                        let _: () = msg_send![button, setAction: sel!(keySwitchStatusClicked:)];
                        let _: isize = msg_send![button, sendActionOn: CLICK_MASK];
                        let icon = tray_icon();
                        if !icon.is_null() {
                            let _: () = msg_send![button, setImage: icon];
                            let _: () = msg_send![button, setImagePosition: IMAGE_LEFT];
                            let _: () = msg_send![icon, release];
                        }
                        let _: () = msg_send![button, setToolTip: string("KeySwitch UA")];
                    }
                    let mut guard = locked();
                    guard.item = item.to::<usize>();
                    guard.menu = menu.to::<usize>();
                    guard.target = target.to::<usize>();
                    guard.handler = Some(handler);
                }
                Ok(())
            })?;
            let tray = StatusItem;
            tray.update(state);
            Ok(tray)
        }

        pub fn update(&self, state: TrayState) {
            let title = state.label().to_owned();
            let item = {
                let mut guard = locked();
                guard.state = state;
                guard.item.pointer_mut::<AnyObject>()
            };
            if item.is_null() {
                return;
            }
            objc2::rc::autoreleasepool(|_| {
                // SAFETY: updates owned status item title on main thread.
                unsafe {
                    let button: Id = msg_send![item, button];
                    if !button.is_null() {
                        let _: () = msg_send![button, setTitle: string(&title)];
                    }
                }
            });
        }

        pub fn close(&self) {
            let mut guard = locked();
            let item = std::mem::take(&mut guard.item).pointer_mut::<AnyObject>();
            if item.is_null() {
                return;
            }
            // SAFETY: removes owned item from system status bar on main thread.
            unsafe {
                let bar: Id = msg_send![class!(NSStatusBar), systemStatusBar];
                let _: () = msg_send![bar, removeStatusItem: item];
                let _: () = msg_send![item, release];
            }
        }
    }

}
