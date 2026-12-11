//! Printing a PDF file (a running order, `service.print_order`) with the
//! computer's own print dialog, where the printer, copies and pages are
//! chosen.
//!
//! - **macOS.** `PDFKit`'s print operation, as a sheet on Opal's window:
//!   the system's print panel with its preview, scaled down to fit the
//!   paper chosen.
//! - **Windows.** The system's Print dialog; then each page chosen is drawn
//!   by pdfium at the printer's resolution and sent to it.
//! - **Linux.** No print dialog that every desktop has: the file opens in
//!   the PDF viewer, to print from there.
//!
//! Each runs on the window thread, as the dialogs must.

use std::path::Path;

/// Prints the PDF at `path`, a running order called `title`, with the
/// computer's print dialog, or says why it couldn't. Runs on the window
/// thread.
pub(crate) fn print_pdf(path: &Path, title: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        mac::print(path, title)
    }
    #[cfg(target_os = "windows")]
    {
        win::print(path, title)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = title;
        crate::pickers::open_in_system(path)
    }
}

#[cfg(target_os = "macos")]
mod mac {
    #![allow(unsafe_code, reason = "PDFKit and AppKit through objc2")]
    use std::path::Path;

    use objc2::MainThreadMarker;
    use objc2::msg_send;
    use objc2::rc::{Allocated, Retained};
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2_app_kit::{NSApplication, NSPrintInfo, NSPrintOperation};
    use objc2_foundation::{NSString, NSURL};

    // PDFKit, for its PDF document's print operation. Part of macOS.
    #[link(name = "PDFKit", kind = "framework")]
    unsafe extern "C" {}

    /// `PDFKit`'s `kPDFPrintPageScaleDownToFit`: pages larger than the paper
    /// are made smaller; others print at their own size.
    const SCALE_DOWN_TO_FIT: isize = 2;

    pub(super) fn print(path: &Path, title: &str) -> Result<(), String> {
        let mtm = MainThreadMarker::new().ok_or("printing must start on the main thread")?;
        let file = NSString::from_str(&path.to_string_lossy());
        let url = NSURL::fileURLWithPath(&file);
        let class = AnyClass::get(c"PDFDocument").ok_or("PDFKit isn't available")?;
        // SAFETY: `PDFDocument` is an `NSObject` subclass whose
        // `initWithURL:` takes an `NSURL` and returns the document, or nil
        // when the file can't be read.
        let document: Option<Retained<AnyObject>> = unsafe {
            let allocated: Allocated<AnyObject> = msg_send![class, alloc];
            msg_send![allocated, initWithURL: &*url]
        };
        let document = document.ok_or("the printout couldn't be read")?;
        let info = NSPrintInfo::sharedPrintInfo();
        // SAFETY: `printOperationForPrintInfo:scalingMode:autoRotate:`
        // takes a print info, a `PDFPrintScalingMode` (an `NSInteger`) and
        // a `BOOL`, and returns an `NSPrintOperation` (nil when the
        // document has no pages).
        let operation: Option<Retained<NSPrintOperation>> = unsafe {
            msg_send![
                &*document,
                printOperationForPrintInfo: &*info,
                scalingMode: SCALE_DOWN_TO_FIT,
                autoRotate: true
            ]
        };
        let operation = operation.ok_or("the printout has no pages")?;
        operation.setJobTitle(Some(&NSString::from_str(title)));
        operation.setShowsPrintPanel(true);
        operation.setShowsProgressPanel(true);
        let app = NSApplication::sharedApplication(mtm);
        match app.keyWindow().or_else(|| app.mainWindow()) {
            // SAFETY: no delegate, so no selector or context is needed.
            Some(window) => unsafe {
                operation.runOperationModalForWindow_delegate_didRunSelector_contextInfo(
                    &window,
                    None,
                    None,
                    std::ptr::null_mut(),
                );
            },
            None => {
                operation.runOperation();
            }
        }
        Ok(())
    }
}

#[cfg(target_os = "windows")]
mod win {
    #![allow(unsafe_code, reason = "the Win32 print dialog and GDI")]
    use std::path::Path;

    use windows::Win32::Foundation::GlobalFree;
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteDC, GetDeviceCaps, HDC,
        HORZRES, SRCCOPY, StretchDIBits, VERTRES,
    };
    use windows::Win32::Storage::Xps::{AbortDoc, DOCINFOW, EndDoc, EndPage, StartDocW, StartPage};
    use windows::Win32::UI::Controls::Dialogs::{
        PD_NOCURRENTPAGE, PD_NOSELECTION, PD_PAGENUMS, PD_RESULT_PRINT, PD_RETURNDC,
        PD_USEDEVMODECOPIESANDCOLLATE, PRINTDLGEXW, PRINTPAGERANGE, PrintDlgExW,
        START_PAGE_GENERAL,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    use windows::core::PCWSTR;

    /// The most page ranges someone can type in the dialog.
    const RANGES: usize = 16;

    pub(super) fn print(path: &Path, title: &str) -> Result<(), String> {
        if !opal_present::pictures::pdfium_available() {
            // Without pdfium the pages can't be drawn: the PDF viewer
            // prints them instead.
            return crate::pickers::open_in_system(path);
        }
        let count = opal_present::pictures::pdf_page_count(path)?;
        if count == 0 {
            return Err("the printout has no pages".into());
        }
        // SAFETY: plain window queries.
        let owner = unsafe {
            let active = GetActiveWindow();
            if active.is_invalid() {
                GetForegroundWindow()
            } else {
                active
            }
        };
        let mut ranges = [PRINTPAGERANGE::default(); RANGES];
        ranges[0] = PRINTPAGERANGE {
            nFromPage: 1,
            nToPage: count,
        };
        let mut dialog = PRINTDLGEXW {
            lStructSize: u32::try_from(std::mem::size_of::<PRINTDLGEXW>()).unwrap_or(0),
            hwndOwner: owner,
            Flags: PD_RETURNDC | PD_NOSELECTION | PD_NOCURRENTPAGE | PD_USEDEVMODECOPIESANDCOLLATE,
            nPageRanges: 1,
            nMaxPageRanges: u32::try_from(RANGES).unwrap_or(1),
            lpPageRanges: ranges.as_mut_ptr(),
            nMinPage: 1,
            nMaxPage: count,
            nCopies: 1,
            nStartPage: START_PAGE_GENERAL,
            ..Default::default()
        };
        // SAFETY: `dialog` is filled in as PrintDlgEx asks, its page
        // ranges live until it returns, and its handles are freed below.
        let shown = unsafe { PrintDlgExW(&raw mut dialog) };
        let result = shown.map_err(|e| e.to_string()).and_then(|()| {
            if dialog.dwResultAction != PD_RESULT_PRINT || dialog.hDC.is_invalid() {
                return Ok(());
            }
            let pages: Vec<u32> = if (dialog.Flags & PD_PAGENUMS).0 != 0 {
                let chosen = usize::try_from(dialog.nPageRanges).unwrap_or(0).min(RANGES);
                ranges[..chosen]
                    .iter()
                    .flat_map(|range| range.nFromPage.max(1)..=range.nToPage.min(count))
                    .collect()
            } else {
                (1..=count).collect()
            };
            send(dialog.hDC, path, title, &pages)
        });
        // SAFETY: the dialog's own handles, each freed once.
        unsafe {
            if !dialog.hDC.is_invalid() {
                let _ = DeleteDC(dialog.hDC);
            }
            if !dialog.hDevMode.is_invalid() {
                let _ = GlobalFree(Some(dialog.hDevMode));
            }
            if !dialog.hDevNames.is_invalid() {
                let _ = GlobalFree(Some(dialog.hDevNames));
            }
        }
        result
    }

    /// Draws `pages` (from 1) of the PDF at `path` on printer `dc`, each
    /// as large as the printable area allows, centred.
    fn send(dc: HDC, path: &Path, title: &str, pages: &[u32]) -> Result<(), String> {
        let name: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
        let document = DOCINFOW {
            cbSize: i32::try_from(std::mem::size_of::<DOCINFOW>()).unwrap_or(0),
            lpszDocName: PCWSTR(name.as_ptr()),
            ..Default::default()
        };
        // SAFETY: `dc` is the printer's, from the dialog; `document`
        // outlives the call.
        let (width, height) = unsafe {
            if StartDocW(dc, &raw const document) <= 0 {
                return Err("the printer didn't start the printout".into());
            }
            (
                GetDeviceCaps(Some(dc), HORZRES),
                GetDeviceCaps(Some(dc), VERTRES),
            )
        };
        let longest = u32::try_from(width.max(height))
            .unwrap_or(2480)
            .clamp(600, 4200);
        for &page in pages {
            let drawn = opal_present::pictures::pdf_page(path, page - 1, longest).and_then(
                |(pixel_width, pixel_height, rgba)| {
                    // SAFETY: as above; the pixels live until the call
                    // returns.
                    unsafe { draw_page(dc, (width, height), pixel_width, pixel_height, &rgba) }
                },
            );
            if let Err(problem) = drawn {
                // SAFETY: as above.
                unsafe {
                    AbortDoc(dc);
                }
                return Err(problem);
            }
        }
        // SAFETY: as above.
        unsafe {
            EndDoc(dc);
        }
        Ok(())
    }

    /// Draws one page's pixels (RGBA, `pixel_width` × `pixel_height`) on a
    /// new page of printer `dc`, whose printable area is `area` pixels.
    unsafe fn draw_page(
        dc: HDC,
        area: (i32, i32),
        pixel_width: u32,
        pixel_height: u32,
        rgba: &[u8],
    ) -> Result<(), String> {
        let (Ok(source_width), Ok(source_height)) =
            (i32::try_from(pixel_width), i32::try_from(pixel_height))
        else {
            return Err("the page is too large to print".into());
        };
        // GDI wants blue, green, red and a spare byte.
        let mut bgrx = Vec::with_capacity(rgba.len());
        for [red, green, blue, _] in rgba.as_chunks::<4>().0 {
            bgrx.extend_from_slice(&[*blue, *green, *red, 0]);
        }
        // As large as fits, keeping the page's shape, centred.
        let scale = (f64::from(area.0) / f64::from(source_width))
            .min(f64::from(area.1) / f64::from(source_height));
        #[allow(clippy::cast_possible_truncation, reason = "printer pixels")]
        let (shown_width, shown_height) = (
            (f64::from(source_width) * scale).round() as i32,
            (f64::from(source_height) * scale).round() as i32,
        );
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: u32::try_from(std::mem::size_of::<BITMAPINFOHEADER>()).unwrap_or(0),
                biWidth: source_width,
                // Negative: the rows go from the top down.
                biHeight: -source_height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: the caller's printer `dc`; `bgrx` and `info` describe
        // the same `source_width` × `source_height` pixels.
        unsafe {
            if StartPage(dc) <= 0 {
                return Err("the printer didn't start a page".into());
            }
            StretchDIBits(
                dc,
                (area.0 - shown_width) / 2,
                (area.1 - shown_height) / 2,
                shown_width,
                shown_height,
                0,
                0,
                source_width,
                source_height,
                Some(bgrx.as_ptr().cast()),
                &raw const info,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
            if EndPage(dc) <= 0 {
                return Err("the printer didn't finish a page".into());
            }
        }
        Ok(())
    }
}
