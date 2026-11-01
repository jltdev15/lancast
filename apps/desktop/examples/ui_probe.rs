//! Captures only LANCast's own test window for layout inspection.
#[path = "../src/backend.rs"]
mod backend;
#[path = "../src/branding.rs"]
mod branding;
#[path = "../src/timing.rs"]
mod timing;
#[path = "../src/ui.rs"]
mod ui;
use iced::{Element, Task};
use std::time::{Duration, Instant};
struct Probe {
    app: ui::App,
    start: Instant,
    captured: bool,
    quit_requested: bool,
}
#[derive(Debug, Clone)]
enum Msg {
    App(ui::Message),
    Tick,
    Window(Option<iced::window::Id>),
    Image(iced::window::Screenshot),
}
impl Probe {
    fn new() -> Self {
        let _ = ui::Message::Focus(false);
        let _ = ui::Message::Escape;
        Self {
            app: ui::App::new(),
            start: Instant::now(),
            captured: false,
            quit_requested: false,
        }
    }
    fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::App(m) => return self.app.update(m).map(Msg::App),
            Msg::Tick => {
                let task = self.app.update(ui::Message::Tick).map(Msg::App);
                if !self.captured && self.start.elapsed() > Duration::from_secs(3) {
                    self.captured = true;
                    return iced::window::latest().map(Msg::Window);
                }
                if !self.quit_requested && self.start.elapsed() > Duration::from_secs(6) {
                    self.quit_requested = true;
                    return self.app.update(ui::Message::QuitConfirmed).map(Msg::App);
                }
                return task;
            }
            Msg::Window(Some(id)) => return iced::window::screenshot(id).map(Msg::Image),
            Msg::Image(s) => {
                let p = std::env::var("LANCAST_UI_QA")
                    .unwrap_or_else(|_| "/tmp/lancast-ui.rgba".into());
                std::fs::write(&p, &s.rgba).expect("QA screenshot");
                std::fs::write(
                    format!("{p}.size"),
                    format!("{} {}", s.size.width, s.size.height),
                )
                .expect("QA size");
            }
            _ => {}
        }
        Task::none()
    }
    fn view(&self) -> Element<'_, Msg> {
        self.app.view().map(Msg::App)
    }
}
fn main() -> iced::Result {
    iced::application(Probe::new, Probe::update, Probe::view)
        .title(|_: &Probe| format!("{} · UI verification", branding::display_name()))
        .settings(iced::Settings {
            id: Some(branding::APP_ID.into()),
            ..Default::default()
        })
        .theme(iced::Theme::Dark)
        .window(branding::window_settings())
        .subscription(|_| {
            iced::Subscription::batch([
                iced::time::every(timing::UI_TICK).map(|_| Msg::Tick),
                iced::window::close_requests().map(|_| Msg::App(ui::Message::CloseRequested)),
                iced::window::resize_events()
                    .map(|(_, size)| Msg::App(ui::Message::Viewport(size))),
            ])
        })
        .run()
}
