//! Focus-gated OS keyboard polling for [`crate::feeder`].
//!
//! Keys are read only while a supervised session is attached *and* owns
//! keyboard focus:
//! - **Windows:** `GetForegroundWindow()`'s owning PID belongs to the running
//!   [`Group`] (never the launcher itself), then `GetAsyncKeyState` checks
//!   only the keys bound in the active [`KeyMap`](rea_launcher::wheel::KeyMap).
//! - **Linux:** `libxcb.so.1` is loaded dynamically (`dlopen`) so headless
//!   containers without X11 libraries still run, and per-request XCB replies
//!   never touch Xlib's process-global `XSetErrorHandler`. When the session
//!   runs inside its own XWayland server (such as `gamescope`, whose inner
//!   `DISPLAY` differs from the launcher's), `gamescope` itself gates input
//!   to focus; when sharing the desktop's `DISPLAY` (`--no-gamescope`), focus
//!   is verified against `_NET_WM_PID` on the focused / active X11 window
//!   (fail-closed if another window or the launcher is focused).

#[cfg(any(target_os = "linux", test))]
use rea_launcher::wheel::Key;
use rea_launcher::wheel::KeyState;

use crate::group::Group;

/// Focus snapshot of the running session, refreshed from [`crate::supervise`]
/// and sent to the input thread over [`crate::feeder::Command`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionFocus {
    active: bool,
    #[cfg(windows)]
    focused: bool,
    #[cfg(target_os = "linux")]
    display: Option<String>,
    #[cfg(target_os = "linux")]
    private_display: bool,
    #[cfg(target_os = "linux")]
    pids: Vec<u32>,
}

impl SessionFocus {
    /// Captures the current focus / X11 target state of `group`.
    pub fn of(group: &Group) -> SessionFocus {
        #[cfg(windows)]
        {
            SessionFocus {
                active: true,
                focused: group.has_foreground_window(),
            }
        }
        #[cfg(target_os = "linux")]
        {
            let (display, private_display, pids) = group.x11_session();
            SessionFocus {
                active: true,
                display,
                private_display,
                pids,
            }
        }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }
}

/// Builds a 256-entry X11 keycode -> [`KeyState`] table from a flat
/// `xcb_get_keyboard_mapping` keysym array (`count` keycodes starting at
/// `min_keycode`, `per_code` keysyms per keycode).
#[cfg(any(target_os = "linux", test))]
fn build_keycode_table(min_keycode: u8, per_code: u8, syms: &[u32]) -> [KeyState; 256] {
    let mut table = [KeyState::EMPTY; 256];
    let step = usize::from(per_code);
    if step == 0 {
        return table;
    }
    for (idx, row) in syms.chunks(step).enumerate() {
        let Some(code) = min_keycode.checked_add(idx as u8) else {
            break;
        };
        let mut mask = KeyState::EMPTY;
        for &k in &Key::ALL {
            let targets = k.x11_keysyms();
            if row.iter().any(|&ks| ks != 0 && targets.contains(&ks)) {
                mask.insert(k);
            }
        }
        table[usize::from(code)] = mask;
    }
    table
}

/// Intersects a 32-byte X11 `QueryKeymap` bit vector with `table` and `bound`.
#[cfg(any(target_os = "linux", test))]
fn decode_keymap_bytes(bytes: &[u8; 32], table: &[KeyState; 256], bound: KeyState) -> KeyState {
    let mut out = KeyState::EMPTY;
    for (byte_idx, &b) in bytes.iter().enumerate() {
        if b == 0 {
            continue;
        }
        for bit in 0..8usize {
            if b & (1 << bit) != 0 {
                let code = byte_idx * 8 + bit;
                for k in table[code].keys() {
                    if bound.contains(k) {
                        out.insert(k);
                    }
                }
            }
        }
    }
    out
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;

    use super::*;

    pub(crate) struct KeyboardReader;

    impl KeyboardReader {
        pub(crate) fn new() -> Self {
            Self
        }

        pub(crate) fn poll(&mut self, focus: &SessionFocus, bound: KeyState) -> Option<KeyState> {
            if !focus.active || !focus.focused {
                return None;
            }
            if bound.is_empty() {
                return Some(KeyState::EMPTY);
            }
            let mut held = KeyState::EMPTY;
            for key in bound.keys() {
                // SAFETY: GetAsyncKeyState is a plain Win32 query taking a VK code.
                let state = unsafe { GetAsyncKeyState(key.win32_vk()) };
                if (state as u16) & 0x8000 != 0 {
                    held.insert(key);
                }
            }
            Some(held)
        }

        pub(crate) fn detach(&mut self) {}
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use std::ffi::{CStr, CString, c_char, c_int, c_uint, c_void};
    use std::time::{Duration, Instant};

    use super::*;

    const FOCUS_CHECK_EVERY: Duration = Duration::from_millis(40);
    const XCB_ATOM_ANY: u32 = 0;

    #[repr(C)]
    struct XcbConnection {
        _priv: [u8; 0],
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct XcbCookie {
        sequence: c_uint,
    }

    #[repr(C)]
    struct XcbSetup {
        status: u8,
        pad0: u8,
        protocol_major_version: u16,
        protocol_minor_version: u16,
        length: u16,
        release_number: u32,
        resource_id_base: u32,
        resource_id_mask: u32,
        motion_buffer_size: u32,
        vendor_len: u16,
        maximum_request_length: u16,
        roots_len: u8,
        pixmap_formats_len: u8,
        image_byte_order: u8,
        bitmap_format_bit_order: u8,
        bitmap_format_scanline_unit: u8,
        bitmap_format_scanline_pad: u8,
        min_keycode: u8,
        max_keycode: u8,
        pad1: [u8; 4],
    }

    #[repr(C)]
    struct XcbScreen {
        root: u32,
        default_colormap: u32,
        white_pixel: u32,
        black_pixel: u32,
        current_input_masks: u32,
        width_in_pixels: u16,
        height_in_pixels: u16,
        width_in_millimeters: u16,
        height_in_millimeters: u16,
        min_installed_maps: u16,
        max_installed_maps: u16,
        root_visual: u32,
        backing_stores: u8,
        save_unders: u8,
        root_depth: u8,
        allowed_depths_len: u8,
    }

    #[repr(C)]
    struct XcbScreenIterator {
        data: *mut XcbScreen,
        rem: c_int,
        index: c_int,
    }

    #[repr(C)]
    struct XcbQueryKeymapReply {
        response_type: u8,
        pad0: u8,
        sequence: u16,
        length: u32,
        keys: [u8; 32],
    }

    #[repr(C)]
    struct XcbGetKeyboardMappingReply {
        response_type: u8,
        keysyms_per_keycode: u8,
        sequence: u16,
        length: u32,
        pad0: [u8; 24],
    }

    #[repr(C)]
    struct XcbGetInputFocusReply {
        response_type: u8,
        revert_to: u8,
        sequence: u16,
        length: u32,
        focus: u32,
    }

    #[repr(C)]
    struct XcbQueryTreeReply {
        response_type: u8,
        pad0: u8,
        sequence: u16,
        length: u32,
        root: u32,
        parent: u32,
        children_len: u16,
        pad1: [u8; 14],
    }

    #[repr(C)]
    struct XcbInternAtomReply {
        response_type: u8,
        pad0: u8,
        sequence: u16,
        length: u32,
        atom: u32,
    }

    #[repr(C)]
    struct XcbGetPropertyReply {
        response_type: u8,
        format: u8,
        sequence: u16,
        length: u32,
        r#type: u32,
        bytes_after: u32,
        value_len: u32,
        pad0: [u8; 12],
    }

    struct XcbLib {
        _handle: *mut c_void,
        connect: unsafe extern "C" fn(*const c_char, *mut c_int) -> *mut XcbConnection,
        connection_has_error: unsafe extern "C" fn(*mut XcbConnection) -> c_int,
        disconnect: unsafe extern "C" fn(*mut XcbConnection),
        get_setup: unsafe extern "C" fn(*mut XcbConnection) -> *const XcbSetup,
        setup_roots_iterator: unsafe extern "C" fn(*const XcbSetup) -> XcbScreenIterator,
        query_keymap: unsafe extern "C" fn(*mut XcbConnection) -> XcbCookie,
        query_keymap_reply: unsafe extern "C" fn(
            *mut XcbConnection,
            XcbCookie,
            *mut *mut c_void,
        ) -> *mut XcbQueryKeymapReply,
        get_keyboard_mapping: unsafe extern "C" fn(*mut XcbConnection, u8, u8) -> XcbCookie,
        get_keyboard_mapping_reply: unsafe extern "C" fn(
            *mut XcbConnection,
            XcbCookie,
            *mut *mut c_void,
        )
            -> *mut XcbGetKeyboardMappingReply,
        get_keyboard_mapping_keysyms:
            unsafe extern "C" fn(*const XcbGetKeyboardMappingReply) -> *mut u32,
        get_keyboard_mapping_keysyms_length:
            unsafe extern "C" fn(*const XcbGetKeyboardMappingReply) -> c_int,
        get_input_focus: unsafe extern "C" fn(*mut XcbConnection) -> XcbCookie,
        get_input_focus_reply: unsafe extern "C" fn(
            *mut XcbConnection,
            XcbCookie,
            *mut *mut c_void,
        ) -> *mut XcbGetInputFocusReply,
        query_tree: unsafe extern "C" fn(*mut XcbConnection, u32) -> XcbCookie,
        query_tree_reply: unsafe extern "C" fn(
            *mut XcbConnection,
            XcbCookie,
            *mut *mut c_void,
        ) -> *mut XcbQueryTreeReply,
        query_tree_children: unsafe extern "C" fn(*const XcbQueryTreeReply) -> *mut u32,
        query_tree_children_length: unsafe extern "C" fn(*const XcbQueryTreeReply) -> c_int,
        intern_atom: unsafe extern "C" fn(*mut XcbConnection, u8, u16, *const c_char) -> XcbCookie,
        intern_atom_reply: unsafe extern "C" fn(
            *mut XcbConnection,
            XcbCookie,
            *mut *mut c_void,
        ) -> *mut XcbInternAtomReply,
        get_property:
            unsafe extern "C" fn(*mut XcbConnection, u8, u32, u32, u32, u32, u32) -> XcbCookie,
        get_property_reply: unsafe extern "C" fn(
            *mut XcbConnection,
            XcbCookie,
            *mut *mut c_void,
        ) -> *mut XcbGetPropertyReply,
        get_property_value: unsafe extern "C" fn(*const XcbGetPropertyReply) -> *mut c_void,
        get_property_value_length: unsafe extern "C" fn(*const XcbGetPropertyReply) -> c_int,
    }

    impl XcbLib {
        fn load() -> Option<XcbLib> {
            // SAFETY: loading libxcb.so.1 with RTLD_LAZY | RTLD_LOCAL and
            // resolving its documented C ABI entry points; handle is kept open
            // for the life of XcbLib.
            unsafe {
                let handle =
                    libc::dlopen(c"libxcb.so.1".as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
                if handle.is_null() {
                    return None;
                }
                macro_rules! sym {
                    ($name:literal) => {{
                        let c =
                            CStr::from_bytes_with_nul_unchecked(concat!($name, "\0").as_bytes());
                        let p = libc::dlsym(handle, c.as_ptr());
                        if p.is_null() {
                            libc::dlclose(handle);
                            return None;
                        }
                        #[expect(clippy::missing_transmute_annotations)]
                        std::mem::transmute(p)
                    }};
                }
                Some(XcbLib {
                    _handle: handle,
                    connect: sym!("xcb_connect"),
                    connection_has_error: sym!("xcb_connection_has_error"),
                    disconnect: sym!("xcb_disconnect"),
                    get_setup: sym!("xcb_get_setup"),
                    setup_roots_iterator: sym!("xcb_setup_roots_iterator"),
                    query_keymap: sym!("xcb_query_keymap"),
                    query_keymap_reply: sym!("xcb_query_keymap_reply"),
                    get_keyboard_mapping: sym!("xcb_get_keyboard_mapping"),
                    get_keyboard_mapping_reply: sym!("xcb_get_keyboard_mapping_reply"),
                    get_keyboard_mapping_keysyms: sym!("xcb_get_keyboard_mapping_keysyms"),
                    get_keyboard_mapping_keysyms_length: sym!(
                        "xcb_get_keyboard_mapping_keysyms_length"
                    ),
                    get_input_focus: sym!("xcb_get_input_focus"),
                    get_input_focus_reply: sym!("xcb_get_input_focus_reply"),
                    query_tree: sym!("xcb_query_tree"),
                    query_tree_reply: sym!("xcb_query_tree_reply"),
                    query_tree_children: sym!("xcb_query_tree_children"),
                    query_tree_children_length: sym!("xcb_query_tree_children_length"),
                    intern_atom: sym!("xcb_intern_atom"),
                    intern_atom_reply: sym!("xcb_intern_atom_reply"),
                    get_property: sym!("xcb_get_property"),
                    get_property_reply: sym!("xcb_get_property_reply"),
                    get_property_value: sym!("xcb_get_property_value"),
                    get_property_value_length: sym!("xcb_get_property_value_length"),
                })
            }
        }
    }

    struct XcbConn {
        display: String,
        conn: *mut XcbConnection,
        root: u32,
        net_wm_pid: u32,
        net_active_window: u32,
        table: [KeyState; 256],
        shared_focus: Option<(Instant, bool)>,
    }

    impl XcbConn {
        fn open(lib: &XcbLib, display: &str) -> Option<XcbConn> {
            let c_disp = CString::new(display).ok()?;
            // SAFETY: XCB calls use the connection opened here, check for
            // errors and null pointers on every reply, and free each heap
            // reply with libc::free.
            unsafe {
                let conn = (lib.connect)(c_disp.as_ptr(), std::ptr::null_mut());
                if conn.is_null() || (lib.connection_has_error)(conn) != 0 {
                    if !conn.is_null() {
                        (lib.disconnect)(conn);
                    }
                    return None;
                }
                let setup = (lib.get_setup)(conn);
                if setup.is_null() {
                    (lib.disconnect)(conn);
                    return None;
                }
                let iter = (lib.setup_roots_iterator)(setup);
                let root = if !iter.data.is_null() && iter.rem > 0 {
                    (*iter.data).root
                } else {
                    0
                };
                let min_kc = (*setup).min_keycode;
                let max_kc = (*setup).max_keycode;
                let count =
                    (u16::from(max_kc).saturating_sub(u16::from(min_kc)) + 1).min(255) as u8;
                let map_cookie = (lib.get_keyboard_mapping)(conn, min_kc, count);
                let map_reply =
                    (lib.get_keyboard_mapping_reply)(conn, map_cookie, std::ptr::null_mut());
                let table = if !map_reply.is_null() {
                    let per_code = (*map_reply).keysyms_per_keycode;
                    let len = (lib.get_keyboard_mapping_keysyms_length)(map_reply).max(0) as usize;
                    let ptr = (lib.get_keyboard_mapping_keysyms)(map_reply);
                    let syms = if !ptr.is_null() && len > 0 {
                        std::slice::from_raw_parts(ptr, len)
                    } else {
                        &[]
                    };
                    let built = build_keycode_table(min_kc, per_code, syms);
                    libc::free(map_reply.cast());
                    built
                } else {
                    [KeyState::EMPTY; 256]
                };
                let net_wm_pid = intern(lib, conn, "_NET_WM_PID");
                let net_active_window = intern(lib, conn, "_NET_ACTIVE_WINDOW");
                Some(XcbConn {
                    display: display.to_owned(),
                    conn,
                    root,
                    net_wm_pid,
                    net_active_window,
                    table,
                    shared_focus: None,
                })
            }
        }

        fn is_healthy(&self, lib: &XcbLib) -> bool {
            // SAFETY: self.conn is open until disconnect.
            unsafe { (lib.connection_has_error)(self.conn) == 0 }
        }

        fn session_owns_shared_focus(&mut self, lib: &XcbLib, pids: &[u32]) -> bool {
            if pids.is_empty() || self.net_wm_pid == 0 {
                return false;
            }
            let now = Instant::now();
            if let Some((at, cached)) = self.shared_focus
                && now.saturating_duration_since(at) < FOCUS_CHECK_EVERY
            {
                return cached;
            }
            let me = std::process::id();
            let owns = self.check_focus_uncached(lib, pids, me);
            self.shared_focus = Some((now, owns));
            owns
        }

        fn check_focus_uncached(&self, lib: &XcbLib, pids: &[u32], me: u32) -> bool {
            // SAFETY: XCB requests on self.conn; every non-null reply is freed.
            unsafe {
                let focus_cookie = (lib.get_input_focus)(self.conn);
                let focus_reply =
                    (lib.get_input_focus_reply)(self.conn, focus_cookie, std::ptr::null_mut());
                let focus_win = if !focus_reply.is_null() {
                    let w = (*focus_reply).focus;
                    libc::free(focus_reply.cast());
                    w
                } else {
                    0
                };
                if focus_win > 1
                    && focus_win != self.root
                    && let Some(pid) = self.lineage_pid(lib, focus_win)
                {
                    return pid != me && pids.contains(&pid);
                }
                if self.root != 0
                    && self.net_active_window != 0
                    && let Some(active) =
                        read_u32_prop(lib, self.conn, self.root, self.net_active_window)
                    && active > 1
                    && active != self.root
                    && let Some(pid) = self.lineage_pid(lib, active)
                {
                    return pid != me && pids.contains(&pid);
                }
                false
            }
        }

        /// Finds `_NET_WM_PID` on `win`, its ancestors up to `root`, or direct
        /// children of a reparented frame window.
        fn lineage_pid(&self, lib: &XcbLib, start: u32) -> Option<u32> {
            let mut cur = start;
            let mut top_frame = start;
            for _ in 0..12 {
                if cur <= 1 || cur == self.root {
                    break;
                }
                if let Some(pid) = read_u32_prop(lib, self.conn, cur, self.net_wm_pid) {
                    return Some(pid);
                }
                top_frame = cur;
                // SAFETY: valid XCB connection; reply is freed before continuing.
                unsafe {
                    let cookie = (lib.query_tree)(self.conn, cur);
                    let reply = (lib.query_tree_reply)(self.conn, cookie, std::ptr::null_mut());
                    if reply.is_null() {
                        break;
                    }
                    let parent = (*reply).parent;
                    let root = (*reply).root;
                    libc::free(reply.cast());
                    if parent == 0 || parent == root || parent == cur {
                        break;
                    }
                    cur = parent;
                }
            }
            // Check one level of children under the top-level frame for WMs
            // that focus the outer decoration frame instead of the client.
            // SAFETY: valid XCB connection; reply is freed before returning.
            unsafe {
                let cookie = (lib.query_tree)(self.conn, top_frame);
                let reply = (lib.query_tree_reply)(self.conn, cookie, std::ptr::null_mut());
                if reply.is_null() {
                    return None;
                }
                let len = (lib.query_tree_children_length)(reply).clamp(0, 32) as usize;
                let ptr = (lib.query_tree_children)(reply);
                let children = if !ptr.is_null() && len > 0 {
                    std::slice::from_raw_parts(ptr, len).to_vec()
                } else {
                    Vec::new()
                };
                libc::free(reply.cast());
                for child in children {
                    if let Some(pid) = read_u32_prop(lib, self.conn, child, self.net_wm_pid) {
                        return Some(pid);
                    }
                }
            }
            None
        }

        fn query_keys(&self, lib: &XcbLib, bound: KeyState) -> Option<KeyState> {
            // SAFETY: valid XCB connection; reply is freed before returning.
            unsafe {
                let cookie = (lib.query_keymap)(self.conn);
                let reply = (lib.query_keymap_reply)(self.conn, cookie, std::ptr::null_mut());
                if reply.is_null() {
                    return None;
                }
                let bytes = (*reply).keys;
                libc::free(reply.cast());
                Some(decode_keymap_bytes(&bytes, &self.table, bound))
            }
        }

        fn close(self, lib: &XcbLib) {
            // SAFETY: self.conn was opened by xcb_connect and is closed once.
            unsafe { (lib.disconnect)(self.conn) };
        }
    }

    fn intern(lib: &XcbLib, conn: *mut XcbConnection, name: &str) -> u32 {
        // SAFETY: name bytes live for the call; reply is freed before returning.
        unsafe {
            let cookie = (lib.intern_atom)(conn, 0, name.len() as u16, name.as_ptr().cast());
            let reply = (lib.intern_atom_reply)(conn, cookie, std::ptr::null_mut());
            if reply.is_null() {
                return 0;
            }
            let atom = (*reply).atom;
            libc::free(reply.cast());
            atom
        }
    }

    fn read_u32_prop(lib: &XcbLib, conn: *mut XcbConnection, win: u32, prop: u32) -> Option<u32> {
        // SAFETY: XCB property request for 1 32-bit value; reply is freed.
        unsafe {
            let cookie = (lib.get_property)(conn, 0, win, prop, XCB_ATOM_ANY, 0, 1);
            let reply = (lib.get_property_reply)(conn, cookie, std::ptr::null_mut());
            if reply.is_null() {
                return None;
            }
            let val = if (*reply).format == 32
                && (lib.get_property_value_length)(reply) >= 4
                && !(lib.get_property_value)(reply).is_null()
            {
                Some(*((lib.get_property_value)(reply).cast::<u32>()))
            } else {
                None
            };
            libc::free(reply.cast());
            val
        }
    }

    #[derive(Default)]
    pub(crate) struct KeyboardReader {
        lib: Option<XcbLib>,
        attempted_load: bool,
        conn: Option<XcbConn>,
        failed_display: Option<(String, Instant)>,
    }

    impl KeyboardReader {
        pub(crate) fn new() -> Self {
            Self::default()
        }

        pub(crate) fn poll(&mut self, focus: &SessionFocus, bound: KeyState) -> Option<KeyState> {
            if !focus.active || focus.pids.is_empty() {
                self.detach();
                return None;
            }
            let display = focus.display.as_deref()?;
            if !self.attempted_load {
                self.attempted_load = true;
                self.lib = XcbLib::load();
            }
            let lib = self.lib.as_ref()?;

            let needs_reconnect = self
                .conn
                .as_ref()
                .is_none_or(|c| c.display != display || !c.is_healthy(lib));
            if needs_reconnect {
                if let Some(old) = self.conn.take() {
                    old.close(lib);
                }
                if let Some((bad, at)) = &self.failed_display
                    && bad == display
                    && at.elapsed() < Duration::from_millis(500)
                {
                    return None;
                }
                match XcbConn::open(lib, display) {
                    Some(c) => {
                        self.failed_display = None;
                        self.conn = Some(c);
                    }
                    None => {
                        self.failed_display = Some((display.to_owned(), Instant::now()));
                        return None;
                    }
                }
            }

            let conn = self.conn.as_mut()?;
            if !focus.private_display && !conn.session_owns_shared_focus(lib, &focus.pids) {
                return None;
            }
            if bound.is_empty() {
                return Some(KeyState::EMPTY);
            }
            conn.query_keys(lib, bound)
        }

        pub(crate) fn detach(&mut self) {
            if let (Some(lib), Some(conn)) = (self.lib.as_ref(), self.conn.take()) {
                conn.close(lib);
            }
            self.failed_display = None;
        }
    }

    impl Drop for KeyboardReader {
        fn drop(&mut self) {
            self.detach();
        }
    }
}

pub(crate) use imp::KeyboardReader;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keycode_table_maps_x11_keysyms_and_filters_bound_keys() {
        // Synthetic X11 mapping starting at min_keycode = 10, 2 keysyms per code:
        // code 10 -> 'a', 'A'
        // code 11 -> XK_Left, 0
        // code 12 -> XK_KP_End (0xff9c, numpad 1 with NumLock off), XK_KP_1 (0xffb1)
        // code 13 -> 'z', 'Z' (unbound below)
        let syms = [
            b'a' as u32,
            b'A' as u32,
            0xff51,
            0,
            0xff9c,
            0xffb1,
            b'z' as u32,
            b'Z' as u32,
        ];
        let table = build_keycode_table(10, 2, &syms);
        assert!(table[10].contains(Key::A));
        assert!(table[11].contains(Key::Left));
        assert!(table[12].contains(Key::Numpad1));
        assert!(table[13].contains(Key::Z));

        let mut bytes = [0u8; 32];
        // Hold keycodes 10 (A), 12 (Numpad1), and 13 (Z)
        for code in [10usize, 12, 13] {
            bytes[code / 8] |= 1 << (code % 8);
        }
        let bound = KeyState::from_slice(&[Key::A, Key::Left, Key::Numpad1]);
        let held = decode_keymap_bytes(&bytes, &table, bound);
        assert!(held.contains(Key::A));
        assert!(held.contains(Key::Numpad1));
        assert!(!held.contains(Key::Left));
        assert!(!held.contains(Key::Z), "unbound keys are ignored");
    }

    #[test]
    fn inactive_focus_never_reads_keys() {
        let mut reader = KeyboardReader::new();
        let inactive = SessionFocus::default();
        let bound = KeyState::from_slice(&[Key::Left, Key::Right, Key::Up]);
        assert_eq!(reader.poll(&inactive, bound), None);
        reader.detach();
    }
}
