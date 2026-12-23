//! The gallery reading its own window's pixels from the X server it runs on
//! (Linux): what the platform window shows, for the checks of what is drawn
//! (a focus ring, a border, a corner's colour).
//!
//! gpui's Linux window has no way to render to memory, so the checker asks
//! the X server for the window's contents, as `PrintWindow` does on Windows.
//! The window is found by its title, which holds the process id. libX11 is
//! opened at run time, so the example needs no X11 development package and
//! names no crate for it. It reads what the server holds, so the window has
//! to be on a server where nothing covers it: a private `Xvfb`, as
//! `scripts/with-xvfb` starts.

use std::ffi::{CString, c_char, c_int, c_long, c_uint, c_ulong, c_void};
use std::ptr::{null, null_mut};

unsafe extern "C" {
    fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

/// `RTLD_NOW`.
const RTLD_NOW: c_int = 2;
/// `ZPixmap`.
const Z_PIXMAP: c_int = 2;
/// `AnyPropertyType`.
const ANY_PROPERTY_TYPE: c_ulong = 0;
/// The most of a window's title that is read.
const TITLE_WORDS: c_long = 1024;

type Display = c_void;
type Window = c_ulong;

/// The start of Xlib's `XImage`, up to the colour masks.
#[repr(C)]
struct XImage {
    width: c_int,
    height: c_int,
    xoffset: c_int,
    format: c_int,
    data: *const u8,
    byte_order: c_int,
    bitmap_unit: c_int,
    bitmap_bit_order: c_int,
    bitmap_pad: c_int,
    depth: c_int,
    bytes_per_line: c_int,
    bits_per_pixel: c_int,
    red_mask: c_ulong,
    green_mask: c_ulong,
    blue_mask: c_ulong,
}

/// What a request the server refuses does by default is to end the
/// process; this answers it with a failed call instead.
unsafe extern "C" fn ignore_error(_: *mut Display, _: *mut c_void) -> c_int {
    0
}

/// The libX11 calls the capture makes.
struct Xlib {
    open_display: unsafe extern "C" fn(*const c_char) -> *mut Display,
    close_display: unsafe extern "C" fn(*mut Display) -> c_int,
    set_error_handler: unsafe extern "C" fn(unsafe extern "C" fn(*mut Display, *mut c_void) -> c_int) -> *mut c_void,
    default_root_window: unsafe extern "C" fn(*mut Display) -> Window,
    intern_atom: unsafe extern "C" fn(*mut Display, *const c_char, c_int) -> c_ulong,
    query_tree: unsafe extern "C" fn(*mut Display, Window, *mut Window, *mut Window, *mut *mut Window, *mut c_uint) -> c_int,
    get_window_property: unsafe extern "C" fn(
        *mut Display,
        Window,
        c_ulong,
        c_long,
        c_long,
        c_int,
        c_ulong,
        *mut c_ulong,
        *mut c_int,
        *mut c_ulong,
        *mut c_ulong,
        *mut *mut u8,
    ) -> c_int,
    get_geometry: unsafe extern "C" fn(
        *mut Display,
        Window,
        *mut Window,
        *mut c_int,
        *mut c_int,
        *mut c_uint,
        *mut c_uint,
        *mut c_uint,
        *mut c_uint,
    ) -> c_int,
    get_image: unsafe extern "C" fn(*mut Display, Window, c_int, c_int, c_uint, c_uint, c_ulong, c_int) -> *mut XImage,
    destroy_image: unsafe extern "C" fn(*mut XImage) -> c_int,
    free: unsafe extern "C" fn(*mut c_void) -> c_int,
}

impl Xlib {
    /// Opens libX11 and looks its calls up, or says which was missing.
    fn open() -> Result<Self, String> {
        let name = c"libX11.so.6";
        // SAFETY: a library name and a flag; the handle is never closed.
        let lib = unsafe { dlopen(name.as_ptr(), RTLD_NOW) };
        if lib.is_null() {
            return Err("libX11.so.6 can't be opened (install libx11-6)".to_string());
        }
        /// The address of `symbol` as the function type `F`.
        ///
        /// # Safety
        /// `F` must be the function pointer type of the C function.
        unsafe fn find<F: Copy>(lib: *mut c_void, symbol: &str) -> Result<F, String> {
            assert_eq!(size_of::<F>(), size_of::<*mut c_void>());
            let name = CString::new(symbol).map_err(|err| err.to_string())?;
            // SAFETY: a handle from `dlopen` and a C string.
            let address = unsafe { dlsym(lib, name.as_ptr()) };
            if address.is_null() {
                return Err(format!("libX11 has no {symbol}"));
            }
            // SAFETY: the caller's type matches the symbol, and a function
            // pointer is the size of a data pointer (asserted above).
            Ok(unsafe { std::mem::transmute_copy::<*mut c_void, F>(&address) })
        }
        // SAFETY: each type below is the C declaration of its function.
        unsafe {
            Ok(Self {
                open_display: find(lib, "XOpenDisplay")?,
                close_display: find(lib, "XCloseDisplay")?,
                set_error_handler: find(lib, "XSetErrorHandler")?,
                default_root_window: find(lib, "XDefaultRootWindow")?,
                intern_atom: find(lib, "XInternAtom")?,
                query_tree: find(lib, "XQueryTree")?,
                get_window_property: find(lib, "XGetWindowProperty")?,
                get_geometry: find(lib, "XGetGeometry")?,
                get_image: find(lib, "XGetImage")?,
                destroy_image: find(lib, "XDestroyImage")?,
                free: find(lib, "XFree")?,
            })
        }
    }

    /// The window under `window` (itself included) titled `title`, going by
    /// the `_NET_WM_NAME` property gpui sets.
    ///
    /// # Safety
    /// `display` is an open connection.
    unsafe fn find_window(&self, display: *mut Display, window: Window, name_atom: c_ulong, title: &[u8]) -> Option<Window> {
        let (mut kind, mut format, mut items, mut after, mut value) = (0, 0, 0, 0, null_mut());
        // SAFETY: the pointers are to locals the call fills.
        unsafe {
            (self.get_window_property)(
                display,
                window,
                name_atom,
                0,
                TITLE_WORDS,
                0,
                ANY_PROPERTY_TYPE,
                &mut kind,
                &mut format,
                &mut items,
                &mut after,
                &mut value,
            );
        }
        if !value.is_null() {
            // SAFETY: a property of `items` 8-bit units when its format is 8.
            let matched = format == 8 && unsafe { std::slice::from_raw_parts(value, items as usize) } == title;
            // SAFETY: allocated by the call above.
            unsafe { (self.free)(value.cast()) };
            if matched {
                return Some(window);
            }
        }
        let (mut root, mut parent, mut children, mut count) = (0, 0, null_mut(), 0);
        // SAFETY: the pointers are to locals the call fills.
        if unsafe { (self.query_tree)(display, window, &mut root, &mut parent, &mut children, &mut count) } == 0 {
            return None;
        }
        if children.is_null() {
            return None;
        }
        // SAFETY: `count` windows at `children`.
        let ids = unsafe { std::slice::from_raw_parts(children, count as usize) }.to_vec();
        // SAFETY: allocated by the call above.
        unsafe { (self.free)(children.cast()) };
        // SAFETY: `display` is open, as the caller promised.
        ids.into_iter().find_map(|child| unsafe { self.find_window(display, child, name_atom, title) })
    }

    /// The contents of the window titled `title` on `display`.
    ///
    /// # Safety
    /// `display` is an open connection.
    unsafe fn capture_from(&self, display: *mut Display, title: &str) -> Result<Capture, String> {
        // SAFETY: each call below is given the open `display`, and pointers
        // to locals it fills or a string it reads.
        unsafe {
            (self.set_error_handler)(ignore_error);
            let name = CString::new("_NET_WM_NAME").map_err(|err| err.to_string())?;
            let atom = (self.intern_atom)(display, name.as_ptr(), 0);
            let root = (self.default_root_window)(display);
            let Some(window) = self.find_window(display, root, atom, title.as_bytes()) else {
                return Err(format!("no window titled {title:?} on the X server"));
            };
            let (mut at_root, mut x, mut y, mut width, mut height, mut border, mut depth) = (0, 0, 0, 0, 0, 0, 0);
            if (self.get_geometry)(display, window, &mut at_root, &mut x, &mut y, &mut width, &mut height, &mut border, &mut depth) == 0 {
                return Err("the X server gave no geometry for the window".to_string());
            }
            let image = (self.get_image)(display, window, 0, 0, width, height, c_ulong::MAX, Z_PIXMAP);
            if image.is_null() {
                return Err("the X server refused the window's contents (is it mapped and on the screen?)".to_string());
            }
            let capture = Capture::from_image(&*image);
            (self.destroy_image)(image);
            capture
        }
    }
}

/// A window's pixels, three bytes each, top row first.
pub struct Capture {
    pub width: usize,
    pub height: usize,
    rgb: Vec<u8>,
}

impl Capture {
    /// The colour at `(x, y)`, as RGB.
    pub fn rgb(&self, x: usize, y: usize) -> Option<[u8; 3]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let at = (y * self.width + x) * 3;
        Some([self.rgb[at], self.rgb[at + 1], self.rgb[at + 2]])
    }

    /// Reads a 32-bit `ZPixmap`, whatever its byte order and masks.
    ///
    /// # Safety
    /// `image` is what `XGetImage` returned: `data` holds `height` rows of
    /// `bytes_per_line` bytes.
    unsafe fn from_image(image: &XImage) -> Result<Self, String> {
        if image.bits_per_pixel != 32 || image.width <= 0 || image.height <= 0 {
            return Err(format!("the window's image is {} bits per pixel, not 32", image.bits_per_pixel));
        }
        let (width, height, stride) = (image.width as usize, image.height as usize, image.bytes_per_line as usize);
        // SAFETY: as the caller promised.
        let data = unsafe { std::slice::from_raw_parts(image.data, stride * height) };
        let channel = |pixel: u32, mask: c_ulong| {
            let mask = mask as u32;
            let shift = mask.trailing_zeros();
            let top = mask >> shift;
            (((pixel & mask) >> shift) * 255 / top.max(1)) as u8
        };
        let mut rgb = Vec::with_capacity(width * height * 3);
        for row in data.chunks_exact(stride).take(height) {
            for &bytes in row.as_chunks::<4>().0.iter().take(width) {
                // 0 is LSBFirst.
                let pixel = if image.byte_order == 0 { u32::from_le_bytes(bytes) } else { u32::from_be_bytes(bytes) };
                rgb.extend([channel(pixel, image.red_mask), channel(pixel, image.green_mask), channel(pixel, image.blue_mask)]);
            }
        }
        Ok(Self { width, height, rgb })
    }
}

/// The contents of the window titled `title` on the X server `DISPLAY`
/// names, or why they can't be had. Opens a connection of its own, so it
/// may run on any thread.
pub fn capture(title: &str) -> Result<Capture, String> {
    let xlib = Xlib::open()?;
    // SAFETY: a null name is the `DISPLAY` variable.
    let display = unsafe { (xlib.open_display)(null()) };
    if display.is_null() {
        return Err("no X display to read the window from (DISPLAY is unset or refused: run under scripts/with-xvfb)".to_string());
    }
    // SAFETY: `display` is open until the next line.
    let capture = unsafe { xlib.capture_from(display, title) };
    // SAFETY: as above.
    unsafe { (xlib.close_display)(display) };
    capture
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An image of `data`, 2 pixels wide and 1 high, in the masks and byte
    /// order of a typical 24-bit-deep TrueColor visual.
    fn image(data: &[u8], byte_order: c_int) -> XImage {
        XImage {
            width: 2,
            height: 1,
            xoffset: 0,
            format: Z_PIXMAP,
            data: data.as_ptr(),
            byte_order,
            bitmap_unit: 32,
            bitmap_bit_order: 0,
            bitmap_pad: 32,
            depth: 24,
            bytes_per_line: 8,
            bits_per_pixel: 32,
            red_mask: 0xff0000,
            green_mask: 0xff00,
            blue_mask: 0xff,
        }
    }

    #[test]
    fn pixels_are_read_by_their_masks_in_either_byte_order() {
        // Blue, green, red, unused: 0x00RRGGBB little-endian.
        let little = [0x30, 0x20, 0x10, 0, 0xcc, 0xbb, 0xaa, 0];
        let capture = unsafe { Capture::from_image(&image(&little, 0)) }.expect("a 32-bit image");
        assert_eq!((capture.width, capture.height), (2, 1));
        assert_eq!(capture.rgb(0, 0), Some([0x10, 0x20, 0x30]));
        assert_eq!(capture.rgb(1, 0), Some([0xaa, 0xbb, 0xcc]));
        assert_eq!(capture.rgb(2, 0), None);
        assert_eq!(capture.rgb(0, 1), None);
        let big = [0, 0x10, 0x20, 0x30, 0, 0xaa, 0xbb, 0xcc];
        let capture = unsafe { Capture::from_image(&image(&big, 1)) }.expect("a 32-bit image");
        assert_eq!(capture.rgb(1, 0), Some([0xaa, 0xbb, 0xcc]));
    }

    #[test]
    fn an_image_that_isnt_32_bits_is_refused() {
        let data = [0u8; 8];
        let mut image = image(&data, 0);
        image.bits_per_pixel = 16;
        assert!(unsafe { Capture::from_image(&image) }.is_err());
    }
}
