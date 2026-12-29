//! The picture Windows Explorer shows for a file (a video's frame, a song's cover), for the
//! hover card of a file that plays (SPEC §12A, ADR 0146).

use std::path::Path;

/// Width, height and top-down BGRA pixels of `path`'s picture, at most `side` px on its longer
/// side. `None`: the file has none, or this OS is not Windows. Blocking.
#[cfg(not(windows))]
pub fn of(_path: &Path, _side: i32) -> Option<(u32, u32, Vec<u8>)> {
    None
}

/// Width, height and top-down BGRA pixels of `path`'s picture, at most `side` px on its longer
/// side. `None`: the file has none, or this OS is not Windows. Blocking.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn of(path: &Path, side: i32) -> Option<(u32, u32, Vec<u8>)> {
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
    // SAFETY: a successful init is paired with one uninit on this thread, after `read` has
    // released its COM objects. A thread already in another mode works as it is.
    let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let picture = read(path, side);
    if com.is_ok() {
        // SAFETY: see above.
        unsafe { CoUninitialize() };
    }
    picture.ok().flatten()
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn read(path: &Path, side: i32) -> windows::core::Result<Option<(u32, u32, Vec<u8>)>> {
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC,
        GetDIBits, GetObjectW, ReleaseDC,
    };
    use windows::Win32::UI::Shell::{
        IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_THUMBNAILONLY,
    };
    use windows::core::HSTRING;

    // The shell parses no `/`.
    let name = HSTRING::from(path.to_string_lossy().replace('/', "\\"));
    // SAFETY: `name` outlives the call; the bitmap is ours and deleted below, once; `info` and
    // `pixels` are as large as the sizes given with them.
    unsafe {
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&name, None)?;
        let bitmap = item.GetImage(SIZE { cx: side, cy: side }, SIIGBF_THUMBNAILONLY)?;
        let mut info = BITMAP::default();
        let known = GetObjectW(
            bitmap.into(),
            size_of::<BITMAP>() as i32,
            Some((&raw mut info).cast()),
        );
        let (width, height) = (info.bmWidth, info.bmHeight.abs());
        let mut picture = None;
        if known != 0 && width > 0 && height > 0 {
            let mut pixels = vec![0u8; width as usize * height as usize * 4];
            let mut header = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    // Negative: the top row first.
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let screen = GetDC(None);
            let rows = GetDIBits(
                screen,
                bitmap,
                0,
                height as u32,
                Some(pixels.as_mut_ptr().cast()),
                &mut header,
                DIB_RGB_COLORS,
            );
            ReleaseDC(None, screen);
            if rows == height {
                // Frames and covers are opaque, and a 24-bit one leaves alpha at 0.
                for pixel in pixels.as_chunks_mut::<4>().0 {
                    pixel[3] = 255;
                }
                picture = Some((width as u32, height as u32, pixels));
            }
        }
        let _ = DeleteObject(bitmap.into());
        Ok(picture)
    }
}
