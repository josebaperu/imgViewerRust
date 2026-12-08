//! macOS menu bar and Finder "Open With" support.
//!
//! The app bundle in `macos/` is what makes this a Dock app. This module
//! fills in the pieces Launch Services expects at runtime: a File menu, and
//! the `application:openURLs:` callback winit does not provide.

use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use eframe::egui;
use objc2::ffi::class_addMethod;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{define_class, msg_send, sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSApplicationWillFinishLaunchingNotification, NSEventModifierFlags, NSMenu,
    NSMenuItem,
};
use objc2_foundation::{
    NSArray, NSNotification, NSNotificationCenter, NSObject, NSObjectProtocol, NSString, NSURL,
};

static COMMANDS: Mutex<Vec<Command>> = Mutex::new(Vec::new());
static PATHS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
static REPAINT: Mutex<Option<egui::Context>> = Mutex::new(None);
static MENU_INSTALLED: AtomicBool = AtomicBool::new(false);
static HANDLER_INSTALLED: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy)]
pub enum Command {
    OpenFile,
    OpenFolder,
    Close,
    ZoomIn,
    ZoomOut,
    ActualSize,
    Fit,
    Fullscreen,
    RotateCw,
    Next,
    Previous,
    Help,
}

/// Register for launch before the window exists.
///
/// Finder delivers `application:openURLs:` as soon as the app finishes
/// launching. Creating the window can pump that event, so the handler has to
/// be on `WinitApplicationDelegate` before `applicationDidFinishLaunching:`.
pub fn prepare() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let actions = ViewerActions::new(mtm);
    let center = NSNotificationCenter::defaultCenter();
    unsafe {
        let name = NSApplicationWillFinishLaunchingNotification;
        center.addObserver_selector_name_object(
            &actions,
            sel!(willFinishLaunching:),
            Some(name),
            None,
        );
    }
    // The center does not retain its observer.
    std::mem::forget(actions);
    install_open_handler();
}

pub fn install(ctx: &egui::Context) {
    *REPAINT.lock().expect("repaint lock") = Some(ctx.clone());
    install_open_handler();
    if MENU_INSTALLED.swap(true, Ordering::SeqCst) {
        return;
    }
    install_menu();
}

pub fn take_commands() -> Vec<Command> {
    std::mem::take(&mut *COMMANDS.lock().expect("command lock"))
}

pub fn take_paths() -> Vec<PathBuf> {
    std::mem::take(&mut *PATHS.lock().expect("path lock"))
}

fn enqueue(command: Command) {
    COMMANDS.lock().expect("command lock").push(command);
    poke();
}

fn push_path(path: PathBuf) {
    if path.as_os_str().is_empty() {
        return;
    }
    PATHS.lock().expect("path lock").push(path);
    poke();
}

fn poke() {
    if let Some(ctx) = REPAINT.lock().expect("repaint lock").as_ref() {
        ctx.request_repaint();
    }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ImageViewerActions"]
    #[ivars = ()]
    struct ViewerActions;

    impl ViewerActions {
        #[unsafe(method(openFile:))]
        fn open_file(&self, _sender: &AnyObject) {
            enqueue(Command::OpenFile);
        }

        #[unsafe(method(openFolder:))]
        fn open_folder(&self, _sender: &AnyObject) {
            enqueue(Command::OpenFolder);
        }

        #[unsafe(method(closeWindow:))]
        fn close_window(&self, _sender: &AnyObject) {
            enqueue(Command::Close);
        }

        #[unsafe(method(zoomIn:))]
        fn zoom_in(&self, _sender: &AnyObject) {
            enqueue(Command::ZoomIn);
        }

        #[unsafe(method(zoomOut:))]
        fn zoom_out(&self, _sender: &AnyObject) {
            enqueue(Command::ZoomOut);
        }

        #[unsafe(method(actualSize:))]
        fn actual_size(&self, _sender: &AnyObject) {
            enqueue(Command::ActualSize);
        }

        #[unsafe(method(fitWindow:))]
        fn fit_window(&self, _sender: &AnyObject) {
            enqueue(Command::Fit);
        }

        #[unsafe(method(toggleFullscreen:))]
        fn toggle_fullscreen(&self, _sender: &AnyObject) {
            enqueue(Command::Fullscreen);
        }

        #[unsafe(method(rotateClockwise:))]
        fn rotate_clockwise(&self, _sender: &AnyObject) {
            enqueue(Command::RotateCw);
        }

        #[unsafe(method(nextImage:))]
        fn next_image(&self, _sender: &AnyObject) {
            enqueue(Command::Next);
        }

        #[unsafe(method(previousImage:))]
        fn previous_image(&self, _sender: &AnyObject) {
            enqueue(Command::Previous);
        }

        #[unsafe(method(showHelp:))]
        fn show_help(&self, _sender: &AnyObject) {
            enqueue(Command::Help);
        }

        #[unsafe(method(willFinishLaunching:))]
        fn will_finish_launching(&self, _notification: &NSNotification) {
            if !install_open_handler() {
                eprintln!("Image Viewer: could not install the Finder open handler");
            }
        }
    }

    unsafe impl NSObjectProtocol for ViewerActions {}
);

impl ViewerActions {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        unsafe { msg_send![super(this), init] }
    }
}

fn install_menu() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    let Some(main) = app.mainMenu() else {
        return;
    };

    let title = NSString::from_str("Image Viewer");
    if let Some(app_item) = main.itemAtIndex(0) {
        app_item.setTitle(&title);
        if let Some(submenu) = app_item.submenu() {
            submenu.setTitle(&title);
        }
    }

    let actions = ViewerActions::new(mtm);
    let target: &AnyObject = &actions;

    let file_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str("File"));
    add_item(&file_menu, "Open…", sel!(openFile:), "o", NSEventModifierFlags::Command, target);
    add_item(
        &file_menu,
        "Open Folder…",
        sel!(openFolder:),
        "o",
        NSEventModifierFlags::Command | NSEventModifierFlags::Shift,
        target,
    );
    file_menu.addItem(&NSMenuItem::separatorItem(mtm));
    add_item(&file_menu, "Close", sel!(closeWindow:), "w", NSEventModifierFlags::Command, target);
    insert_submenu(&main, "File", &file_menu, 1, mtm);

    let view_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str("View"));
    add_item(
        &view_menu,
        "Next Image",
        sel!(nextImage:),
        "\u{F703}",
        NSEventModifierFlags::Command,
        target,
    );
    add_item(
        &view_menu,
        "Previous Image",
        sel!(previousImage:),
        "\u{F702}",
        NSEventModifierFlags::Command,
        target,
    );
    view_menu.addItem(&NSMenuItem::separatorItem(mtm));
    add_item(&view_menu, "Zoom In", sel!(zoomIn:), "+", NSEventModifierFlags::Command, target);
    add_item(&view_menu, "Zoom Out", sel!(zoomOut:), "-", NSEventModifierFlags::Command, target);
    add_item(&view_menu, "Actual Size", sel!(actualSize:), "0", NSEventModifierFlags::Command, target);
    add_item(&view_menu, "Fit to Window", sel!(fitWindow:), "9", NSEventModifierFlags::Command, target);
    view_menu.addItem(&NSMenuItem::separatorItem(mtm));
    add_item(
        &view_menu,
        "Rotate Clockwise",
        sel!(rotateClockwise:),
        "r",
        NSEventModifierFlags::Command,
        target,
    );
    view_menu.addItem(&NSMenuItem::separatorItem(mtm));
    add_item(
        &view_menu,
        "Enter Full Screen",
        sel!(toggleFullscreen:),
        "f",
        NSEventModifierFlags::Command | NSEventModifierFlags::Control,
        target,
    );
    insert_submenu(&main, "View", &view_menu, 2, mtm);

    let help_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str("Help"));
    add_item(&help_menu, "Keyboard Shortcuts", sel!(showHelp:), "", NSEventModifierFlags::empty(), target);
    insert_submenu(&main, "Help", &help_menu, main.numberOfItems(), mtm);

    // Menu items do not retain their target.
    std::mem::forget(actions);
}

fn insert_submenu(main: &NSMenu, title: &str, menu: &NSMenu, index: isize, mtm: MainThreadMarker) {
    let item = unsafe {
        main.insertItemWithTitle_action_keyEquivalent_atIndex(
            &NSString::from_str(title),
            None,
            &NSString::from_str(""),
            index,
        )
    };
    let _ = mtm;
    item.setSubmenu(Some(menu));
}

fn add_item(
    menu: &NSMenu,
    title: &str,
    action: Sel,
    key: &str,
    modifiers: NSEventModifierFlags,
    target: &AnyObject,
) {
    let item = unsafe {
        menu.addItemWithTitle_action_keyEquivalent(
            &NSString::from_str(title),
            Some(action),
            &NSString::from_str(key),
        )
    };
    if !key.is_empty() {
        item.setKeyEquivalentModifierMask(modifiers);
    }
    unsafe { item.setTarget(Some(target)) };
}

fn install_open_handler() -> bool {
    if HANDLER_INSTALLED.load(Ordering::SeqCst) {
        return true;
    }
    let Some(class) = AnyClass::get(c"WinitApplicationDelegate") else {
        return false;
    };
    HANDLER_INSTALLED.store(true, Ordering::SeqCst);
    let types = c"v@:@@";
    let class = class as *const AnyClass as *mut AnyClass;
    let urls_imp: Imp = unsafe {
        std::mem::transmute::<
            unsafe extern "C-unwind" fn(*mut c_void, Sel, *mut c_void, *mut c_void),
            Imp,
        >(application_open_urls)
    };
    let files_imp: Imp = unsafe {
        std::mem::transmute::<
            unsafe extern "C-unwind" fn(*mut c_void, Sel, *mut c_void, *mut c_void),
            Imp,
        >(application_open_files)
    };
    unsafe {
        let _ = class_addMethod(class, sel!(application:openURLs:), urls_imp, types.as_ptr());
        let _ = class_addMethod(class, sel!(application:openFiles:), files_imp, types.as_ptr());
    }
    true
}

unsafe extern "C-unwind" fn application_open_urls(
    _this: *mut c_void,
    _cmd: Sel,
    _app: *mut c_void,
    urls: *mut c_void,
) {
    if urls.is_null() {
        return;
    }
    let urls = unsafe { &*urls.cast::<NSArray<NSURL>>() };
    for index in 0..urls.count() {
        let url = urls.objectAtIndex(index);
        if !url.isFileURL() {
            continue;
        }
        if let Some(path) = url.path() {
            push_path(PathBuf::from(path.to_string()));
        }
    }
}

unsafe extern "C-unwind" fn application_open_files(
    _this: *mut c_void,
    _cmd: Sel,
    _app: *mut c_void,
    files: *mut c_void,
) {
    if files.is_null() {
        return;
    }
    let files = unsafe { &*files.cast::<NSArray<NSString>>() };
    for index in 0..files.count() {
        push_path(PathBuf::from(files.objectAtIndex(index).to_string()));
    }
}
