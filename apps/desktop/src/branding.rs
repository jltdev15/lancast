//! Shared launcher/window identity and embedded, role-specific vector artwork.
use iced::{Color, Size, widget::image::Handle, window};
use std::sync::LazyLock;

pub const APP_ID: &str = if cfg!(feature = "viewer-only") {
    "org.lancast.LANCast.Viewer"
} else {
    "org.lancast.LANCast"
};

#[cfg(not(feature = "viewer-only"))]
const ICON_RGBA: &[u8] = include_bytes!("../../../assets/branding/lancast-128.rgba");
#[cfg(feature = "viewer-only")]
const ICON_RGBA: &[u8] = include_bytes!("../../../assets/branding/lancast-viewer-128.rgba");

pub fn display_name() -> String {
    if cfg!(feature = "viewer-only") {
        format!("{} Viewer", lancast_core::APP_NAME)
    } else {
        lancast_core::APP_NAME.into()
    }
}

pub fn accent() -> Color {
    if cfg!(feature = "viewer-only") {
        Color::from_rgb8(189, 178, 255)
    } else {
        Color::from_rgb8(131, 223, 255)
    }
}

pub fn image() -> Handle {
    static HANDLE: LazyLock<Handle> =
        LazyLock::new(|| Handle::from_rgba(128, 128, ICON_RGBA.to_vec()));
    HANDLE.clone()
}

pub fn window_settings() -> window::Settings {
    let settings = window::Settings {
        size: Size::new(1180.0, 780.0),
        icon: Some(
            window::icon::from_rgba(ICON_RGBA.to_vec(), 128, 128)
                .expect("Generated LANCast window icon has valid RGBA dimensions"),
        ),
        exit_on_close_request: false,
        ..Default::default()
    };
    #[cfg(target_os = "linux")]
    let settings = {
        let mut settings = settings;
        // Wayland app_id and X11 WM_CLASS must match the installed desktop ID.
        settings.platform_specific.application_id = APP_ID.into();
        settings
    };
    settings
}
