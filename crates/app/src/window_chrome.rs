#[cfg(target_os = "windows")]
pub(crate) fn restore_maximized_window() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, IsZoomed, SW_RESTORE, ShowWindow,
    };

    unsafe {
        let hwnd = GetForegroundWindow();
        if !hwnd.is_null() && IsZoomed(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        }
    }
}
