//! Write a single, explicitly approved item to the Windows clipboard.
//! The clipboard is never read, polled or backed up by this module.

#[cfg(any(windows, test))]
fn unicode_text(text: &str) -> Result<Vec<u8>, String> {
    if text.is_empty() || text.contains('\0') {
        return Err("Select nonempty text without null characters.".into());
    }
    let normalized = text
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "\r\n");
    Ok(normalized
        .encode_utf16()
        .chain(std::iter::once(0))
        .flat_map(u16::to_le_bytes)
        .collect())
}

#[cfg(any(windows, test))]
fn dib(image: &image::RgbImage) -> Vec<u8> {
    // CF_DIB starts directly at BITMAPINFOHEADER. A positive height denotes
    // bottom-up storage. The 32-bit format keeps each scan line DWORD-aligned.
    let (width, height) = image.dimensions();
    let size = width * height * 4; // bounded to 32 MP by media::clipboard_pixels
    let mut out = Vec::with_capacity(40 + size as usize);
    out.extend_from_slice(&40_u32.to_le_bytes());
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes()); // planes
    out.extend_from_slice(&32_u16.to_le_bytes());
    out.extend_from_slice(&0_u32.to_le_bytes()); // BI_RGB
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&[0; 16]); // resolution and palette fields
    for y in (0..height).rev() {
        for x in 0..width {
            let [r, g, b] = image.get_pixel(x, y).0;
            out.extend_from_slice(&[b, g, r, 255]);
        }
    }
    out
}

#[cfg(windows)]
mod native {
    use std::{ffi::c_void, ptr, thread, time::Duration};

    type Handle = *mut c_void;
    const GMEM_MOVEABLE: u32 = 0x0002;
    const HWND_MESSAGE: Handle = -3isize as Handle;
    pub const CF_DIB: u32 = 8;
    pub const CF_UNICODETEXT: u32 = 13;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalAlloc(flags: u32, size: usize) -> Handle;
        fn GlobalLock(memory: Handle) -> *mut u8;
        fn GlobalUnlock(memory: Handle) -> i32;
        fn GlobalFree(memory: Handle) -> Handle;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn CreateWindowExW(
            extended_style: u32,
            class_name: *const u16,
            window_name: *const u16,
            style: u32,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            parent: Handle,
            menu: Handle,
            instance: Handle,
            param: Handle,
        ) -> Handle;
        fn DestroyWindow(window: Handle) -> i32;
        fn OpenClipboard(owner: Handle) -> i32;
        fn CloseClipboard() -> i32;
        fn EmptyClipboard() -> i32;
        fn SetClipboardData(format: u32, memory: Handle) -> Handle;
    }

    struct Allocation(Handle);
    impl Drop for Allocation {
        fn drop(&mut self) {
            // SAFETY: only handles that have not been handed to Windows remain here.
            unsafe {
                GlobalFree(self.0);
            }
        }
    }

    struct Owner(Handle);
    impl Drop for Owner {
        fn drop(&mut self) {
            // SAFETY: this thread created the window. Data is rendered immediately.
            unsafe {
                DestroyWindow(self.0);
            }
        }
    }

    pub fn write(format: u32, bytes: &[u8]) -> Result<(), String> {
        // Allocate before emptying the clipboard, so failures here leave it intact.
        // SAFETY: bytes is nonempty. The locked block contains bytes.len() writable
        // bytes, does not alias the supplied slice and is unlocked before transfer.
        let allocation = unsafe {
            let handle = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
            if handle.is_null() {
                return Err("Windows could not allocate clipboard memory.".into());
            }
            let allocation = Allocation(handle);
            let dest = GlobalLock(handle);
            if dest.is_null() {
                return Err("Windows could not lock clipboard memory.".into());
            }
            ptr::copy_nonoverlapping(bytes.as_ptr(), dest, bytes.len());
            GlobalUnlock(handle);
            allocation
        };

        // OpenClipboard(NULL) and EmptyClipboard leave no owner. Give the
        // clipboard a real HWND even on a background HTTP worker thread.
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        // SAFETY: STATIC is a predefined Windows class, and this NUL-terminated
        // name remains valid for the call. The window has no visible surface.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                ptr::null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        if hwnd.is_null() {
            return Err("Could not create a Windows clipboard owner.".into());
        }
        let owner = Owner(hwnd);
        for attempt in 0..8 {
            if attempt != 0 {
                thread::sleep(Duration::from_millis(20));
            }
            // SAFETY: owner is live through CloseClipboard. A successful
            // SetClipboardData transfers ownership of the unlocked HGLOBAL.
            unsafe {
                if OpenClipboard(owner.0) == 0 {
                    continue;
                }
                let written =
                    EmptyClipboard() != 0 && !SetClipboardData(format, allocation.0).is_null();
                CloseClipboard();
                if written {
                    std::mem::forget(allocation);
                    return Ok(());
                }
                return Err("Windows could not place this item on the clipboard.".into());
            }
        }
        Err("The clipboard is busy. Try again.".into())
    }
}

#[cfg(windows)]
pub fn copy_text(text: &str) -> Result<(), String> {
    native::write(native::CF_UNICODETEXT, &unicode_text(text)?)
}

#[cfg(windows)]
pub fn copy_photo(data: &[u8]) -> Result<(), String> {
    let bytes = dib(&crate::media::clipboard_pixels(data)?);
    native::write(native::CF_DIB, &bytes)
}

#[cfg(not(windows))]
pub fn copy_text(_: &str) -> Result<(), String> {
    Err("Native clipboard support requires Windows.".into())
}

#[cfg(not(windows))]
pub fn copy_photo(_: &[u8]) -> Result<(), String> {
    Err("Native clipboard support requires Windows.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_uses_utf16_crlf_and_a_single_terminal_nul() {
        let bytes = unicode_text("Pagi 👋\nA\r\nB\rC").unwrap();
        let words: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        assert_eq!(
            String::from_utf16(&words).unwrap(),
            "Pagi 👋\r\nA\r\nB\r\nC\0"
        );
        assert!(unicode_text("abc\0hidden").is_err());
        assert!(unicode_text("").is_err());
    }

    #[test]
    fn bitmap_has_windows_header_and_bottom_up_bgrx_pixels() {
        let rgb = image::RgbImage::from_raw(1, 2, vec![255, 0, 0, 1, 2, 3]).unwrap();
        let bytes = dib(&rgb);
        assert_eq!(bytes.len(), 48);
        assert_eq!(&bytes[0..4], &40_u32.to_le_bytes());
        assert_eq!(&bytes[4..8], &1_u32.to_le_bytes());
        assert_eq!(&bytes[8..12], &2_u32.to_le_bytes());
        assert_eq!(&bytes[12..16], &[1, 0, 32, 0]);
        assert_eq!(&bytes[20..24], &8_u32.to_le_bytes());
        assert_eq!(&bytes[40..], &[3, 2, 1, 255, 0, 0, 255, 255]);
    }
}
