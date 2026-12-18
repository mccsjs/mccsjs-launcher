use image::RgbImage;

#[cfg(target_os = "windows")]
pub fn capture_client(pid: u32) -> Option<RgbImage> {
    use std::ffi::c_void;
    use windows_sys::Win32::{
        Foundation::RECT,
        Graphics::Gdi::{
            CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
            ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
        },
        Storage::Xps::{PrintWindow, PW_CLIENTONLY},
        UI::WindowsAndMessaging::{
            GetClientRect, GetForegroundWindow, GetWindowThreadProcessId, IsIconic,
            PW_RENDERFULLCONTENT,
        },
    };

    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return None;
        }
        let mut owner = 0u32;
        GetWindowThreadProcessId(hwnd, &mut owner);
        if owner != pid || IsIconic(hwnd) != 0 {
            return None;
        }
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if GetClientRect(hwnd, &mut rect) == 0 {
            return None;
        }
        let width = rect.right - rect.left;
        let height = rect.bottom - rect.top;
        if width <= 0 || height <= 0 || width > 7680 || height > 4320 {
            return None;
        }

        let screen_dc = GetDC(hwnd);
        if screen_dc.is_null() {
            return None;
        }
        let mem_dc = CreateCompatibleDC(screen_dc);
        if mem_dc.is_null() {
            ReleaseDC(hwnd, screen_dc);
            return None;
        }
        let bitmap = CreateCompatibleBitmap(screen_dc, width, height);
        if bitmap.is_null() {
            DeleteDC(mem_dc);
            ReleaseDC(hwnd, screen_dc);
            return None;
        }
        let old = SelectObject(mem_dc, bitmap);
        let printed = PrintWindow(hwnd, mem_dc, PW_CLIENTONLY | PW_RENDERFULLCONTENT);

        let mut pixels = Vec::new();
        let mut ok = false;
        if printed != 0 {
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            };
            pixels.resize(width as usize * height as usize * 4, 0);
            let lines = GetDIBits(
                mem_dc,
                bitmap,
                0,
                height as u32,
                pixels.as_mut_ptr() as *mut c_void,
                &mut info,
                DIB_RGB_COLORS,
            );
            ok = lines != 0;
        }

        SelectObject(mem_dc, old);
        DeleteObject(bitmap);
        DeleteDC(mem_dc);
        ReleaseDC(hwnd, screen_dc);

        if !ok || is_blank(&pixels) {
            return None;
        }
        let mut rgb = Vec::with_capacity(width as usize * height as usize * 3);
        for pixel in pixels.chunks_exact(4) {
            rgb.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
        }
        RgbImage::from_raw(width as u32, height as u32, rgb)
    }
}

#[cfg(target_os = "windows")]
fn is_blank(bgra: &[u8]) -> bool {
    let mut sum = 0.0f64;
    let mut sum_sq = 0.0f64;
    let mut count = 0.0f64;
    for pixel in bgra.chunks_exact(4).step_by(16) {
        let luma =
            0.114 * f64::from(pixel[0]) + 0.587 * f64::from(pixel[1]) + 0.299 * f64::from(pixel[2]);
        sum += luma;
        sum_sq += luma * luma;
        count += 1.0;
    }
    if count == 0.0 {
        return true;
    }
    let mean = sum / count;
    let variance = (sum_sq / count - mean * mean).max(0.0);
    variance < 16.0
}

#[cfg(not(target_os = "windows"))]
pub fn capture_client(_pid: u32) -> Option<RgbImage> {
    None
}
