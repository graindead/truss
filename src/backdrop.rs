//! Window transparency (Settings > Appearance, beta): frosted glass. The window is created
//! transparent with no GDI surface behind its content (vendor/iced_winit) and presented through
//! a DirectComposition visual (vendor/iced_wgpu); Windows then blurs and tints what's behind it
//! ("acrylic blur behind"), and the app's own background is drawn half see-through over that.
//! Takes effect when Truss starts.
//!
//! Tried and dropped: Windows 11's DWMWA_SYSTEMBACKDROP_TYPE (Mica/Acrylic) has no effect on a
//! window presented this way, extending the frame into the client area paints it black, and
//! without the blur the area behind the content is filled white, so there's no plain
//! see-through mode.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Backdrop {
    #[default]
    Off,
    /// What's behind the window, blurred and tinted.
    Frosted,
}

impl Backdrop {
    pub const ALL: [Backdrop; 2] = [Backdrop::Off, Backdrop::Frosted];

    pub fn key(self) -> &'static str {
        match self {
            Backdrop::Off => "off",
            Backdrop::Frosted => "frosted",
        }
    }

    pub fn from_key(k: &str) -> Self {
        match k {
            // Earlier names of the experiment.
            "acrylic" | "mica" | "clear" => Backdrop::Frosted,
            k => Self::ALL.into_iter().find(|b| b.key() == k).unwrap_or_default(),
        }
    }

    /// How opaque the app's own background is drawn over what's behind, for a see-through
    /// amount from Settings (0.1-1.0; 1.0 shows only the blur).
    pub fn alpha(self, transparency: f32) -> f32 {
        match self {
            Backdrop::Off => 1.0,
            Backdrop::Frosted => 1.0 - transparency.clamp(0.1, 1.0),
        }
    }
}

impl std::fmt::Display for Backdrop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Backdrop::Off => "Off",
            Backdrop::Frosted => "Frosted glass",
        })
    }
}

/// Turns on the blur behind the window `hwnd` (from `iced::window::raw_id`), tinted with `tint`
/// (0-255 RGB).
#[cfg(windows)]
pub fn apply(hwnd: u64, b: Backdrop, tint: [u8; 3]) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows::core::{s, w};

    #[repr(C)]
    struct AccentPolicy {
        state: u32,
        flags: u32,
        /// 0xAABBGGRR
        gradient: u32,
        animation: u32,
    }
    #[repr(C)]
    struct CompositionData {
        attribute: u32,
        data: *mut core::ffi::c_void,
        size: usize,
    }
    type SetWca = unsafe extern "system" fn(HWND, *mut CompositionData) -> i32;
    const WCA_ACCENT_POLICY: u32 = 19;
    const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;

    if b == Backdrop::Off {
        return;
    }
    let hwnd = HWND(hwnd as usize as *mut core::ffi::c_void);
    // SAFETY: SetWindowCompositionAttribute is BOOL(HWND, WINDOWCOMPOSITIONATTRIBDATA*), which
    // `SetWca` matches; both structs are #[repr(C)] copies of Windows' own layouts, and `accent`
    // and `data` outlive the call. A stale or wrong `hwnd` only makes the call fail.
    // nosemgrep: a Windows API call (Rust requires unsafe for these)
    unsafe {
        // Not in the Windows SDK headers, so it's looked up by name.
        let Ok(user32) = GetModuleHandleW(w!("user32.dll")) else { return };
        let Some(f) = GetProcAddress(user32, s!("SetWindowCompositionAttribute")) else { return };
        let set: SetWca = std::mem::transmute(f);
        let mut accent = AccentPolicy {
            state: ACCENT_ENABLE_ACRYLICBLURBEHIND,
            flags: 2,
            gradient: 0x50 << 24 | (tint[2] as u32) << 16 | (tint[1] as u32) << 8 | tint[0] as u32,
            animation: 0,
        };
        let mut data = CompositionData {
            attribute: WCA_ACCENT_POLICY,
            data: &mut accent as *mut AccentPolicy as *mut _,
            size: std::mem::size_of::<AccentPolicy>(),
        };
        set(hwnd, &mut data);
    }
}

#[cfg(not(windows))]
pub fn apply(_hwnd: u64, _b: Backdrop, _tint: [u8; 3]) {}

/// Paints Windows' title bar, where one is shown, in the theme's background with its text
/// colour for the title (0-255 RGB), drops the border line, and rounds the corners.
/// Windows 11 only; Windows 10 ignores these but still switches to dark for a dark theme.
#[cfg(windows)]
pub fn title_bar(hwnd: u64, bg: [u8; 3], text: [u8; 3]) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DWMWINDOWATTRIBUTE, DwmSetWindowAttribute,
    };

    let hwnd = HWND(hwnd as usize as *mut core::ffi::c_void);
    // COLORREF: 0x00BBGGRR.
    let colorref = |c: [u8; 3]| (c[2] as u32) << 16 | (c[1] as u32) << 8 | c[0] as u32;
    let dark = u32::from(bg.iter().map(|&v| u32::from(v)).sum::<u32>() < 3 * 128);
    let set = |attr: DWMWINDOWATTRIBUTE, v: u32| {
        // SAFETY: every attribute set here takes a 4-byte value, and `v` outlives the call.
        // nosemgrep: a Windows API call (Rust requires unsafe for these)
        unsafe {
            // Fails harmlessly on Windows versions without the attribute.
            let _ = DwmSetWindowAttribute(hwnd, attr, &v as *const u32 as *const _, 4);
        }
    };
    set(DWMWA_USE_IMMERSIVE_DARK_MODE, dark);
    set(DWMWA_CAPTION_COLOR, colorref(bg));
    // No border line at all (DWMWA_COLOR_NONE): a solid one looks harsh around frosted glass,
    // and the window's shadow already marks its edge.
    set(DWMWA_BORDER_COLOR, 0xFFFF_FFFE);
    set(DWMWA_TEXT_COLOR, colorref(text));
    // Windows 11 rounds only windows with its own title bar unless asked; Truss draws its own.
    set(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND.0 as u32);
}

#[cfg(not(windows))]
pub fn title_bar(_hwnd: u64, _bg: [u8; 3], _text: [u8; 3]) {}
