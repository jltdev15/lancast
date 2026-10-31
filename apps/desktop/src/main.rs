#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod backend;
mod ui;
use iced::{Subscription, Theme};
fn main() -> iced::Result {
    iced::application(ui::App::new, ui::App::update, ui::App::view)
        .title(lancast_core::APP_NAME)
        .theme(Theme::Dark)
        .window_size((1180.0, 780.0))
        .exit_on_close_request(false)
        .subscription(|_: &ui::App| {
            Subscription::batch([
                iced::time::every(std::time::Duration::from_millis(50)).map(|_| ui::Message::Tick),
                iced::window::close_requests().map(|_| ui::Message::CloseRequested),
                iced::event::listen_with(|event, _, _| match event {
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
