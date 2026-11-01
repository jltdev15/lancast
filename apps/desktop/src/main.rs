#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod backend;
mod branding;
mod timing;
mod ui;
#[cfg(target_os = "windows")]
mod windows_runtime;
use iced::{Subscription, Theme};
fn main() -> iced::Result {
    #[cfg(target_os = "windows")]
    if let Err(e) = windows_runtime::configure() {
        eprintln!("LANCast runtime: {e:#}");
        windows_runtime::show_error(&format!(
            "LANCast could not load its private runtime.\n\n{e:#}"
        ));
        std::process::exit(2);
    }
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--version") {
        println!(
            "{} {} · protocol {} · {}",
            lancast_core::APP_NAME,
            env!("CARGO_PKG_VERSION"),
            lancast_core::PROTOCOL_VERSION,
            if cfg!(feature = "viewer-only") {
                "viewer-only"
            } else {
                "host and viewer"
            }
        );
        return Ok(());
    }
    if args.iter().any(|a| a == "--diagnose") {
        let d = lancast_media::diagnostics();
        println!(
            "{}",
            serde_json::json!({"app":lancast_core::APP_NAME,"version":env!("CARGO_PKG_VERSION"),"protocol":lancast_core::PROTOCOL_VERSION,"viewer_only":cfg!(feature="viewer-only"),"capture":d.backend,"missing_elements":d.missing,"media":"WebRTC DTLS-SRTP / VP8","udp_ports":[lancast_network::rtc::MEDIA_PORT_MIN,lancast_network::rtc::MEDIA_PORT_MAX]})
        );
        if !d.missing.is_empty() {
            std::process::exit(2);
        }
        return Ok(());
    }

    iced::application(ui::App::new, ui::App::update, ui::App::view)
        .title(|_: &ui::App| branding::display_name())
        .settings(iced::Settings {
            id: Some(branding::APP_ID.into()),
            ..Default::default()
        })
        .theme(Theme::Dark)
        .window(branding::window_settings())
        .subscription(|_: &ui::App| {
            Subscription::batch([
                iced::time::every(timing::UI_TICK).map(|_| ui::Message::Tick),
                iced::window::close_requests().map(|_| ui::Message::CloseRequested),
                iced::event::listen_with(|event, _, _| match event {
                    iced::Event::Window(iced::window::Event::Resized(size)) => {
                        Some(ui::Message::Viewport(size))
                    }
                    iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                        key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Tab),
                        modifiers,
                        ..
                    }) => Some(ui::Message::Focus(modifiers.shift())),
                    iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                        key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
                        ..
                    }) => Some(ui::Message::Escape),
                    _ => None,
                }),
            ])
        })
        .run()
}
