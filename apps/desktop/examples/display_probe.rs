//! Render-only fixtures on an owned virtual display. Never initializes capture.
#[path = "../src/backend.rs"]
mod backend;
#[path = "../src/branding.rs"]
mod branding;
#[path = "../src/timing.rs"]
mod timing;
mod ui {
    include!("../src/ui.rs");
    impl App {
        pub fn fixture_start(&mut self, scenario: &str) {
            self.page = match scenario {
                "host" => Page::Host,
                "source" => Page::Source,
                "viewer" => Page::Viewer,
                "settings" => Page::Settings,
                "history" => Page::History,
                "confirm" => Page::Host,
                _ => Page::Welcome,
            };
            if scenario == "confirm" {
                self.confirm = Some("quit");
            }
        }
        pub fn fixture_apply(
            &mut self,
            scenario: &str,
            active: bool,
            handle: &image::Handle,
            frame: &Arc<RgbaFrame>,
        ) {
            if self.closing {
                return;
            }
            self.state = Snapshot {
                has_admin: true,
                authenticated: true,
                busy: false,
                notice: String::new(),
                ..Snapshot::default()
            };
            let scope = LanScope::new(
                "Display fixture adapter".into(),
                "10.77.0.1".parse().unwrap(),
                "255.255.255.0".parse().unwrap(),
            )
            .unwrap();
            self.state.scopes = vec![scope.clone()];
            self.state.selected = Some(scope);
            self.state.fingerprint = ["ABCD"; 16].join(" ");
            let summary = lancast_core::SessionSummary {
                id: lancast_core::SessionId(uuid::Uuid::nil()),
                config: SessionConfig {
                    title: "Long display fixture title with clear words to exercise wrapping on narrow high DPI windows".into(),
                    description: "Generated test content only.".into(),
                    quality: Quality::Balanced,
                    max_participants: 5,
                    approval: true,
                },
                state: if active { MediaState::Sharing } else { MediaState::Lobby },
                locked: false,
                code_required: true,
                admitted: 1,
                generation: 1,
            };
            self.state.code = Some("fixture-code".into());
            if matches!(scenario, "host" | "source" | "confirm") {
                self.state.host = Some(summary.clone());
            }
            if scenario == "source" {
                self.state.preview = active;
            }
            if scenario == "host" {
                self.state.participants = vec![lancast_core::Participant {
                    id: lancast_core::ParticipantId(uuid::Uuid::nil()),
                    name: "Long fixture participant name with wrapping".into(),
                    computer: "Display fixture computer".into(),
                    os: "Linux".into(),
                    ip: "10.77.0.2".parse().unwrap(),
                    joined: chrono::Utc::now(),
                    status: ParticipantStatus::Connected,
                }];
            }
            if scenario == "viewer" {
                self.state.viewer = Some(lancast_network::client::ClientStatus {
                    admitted: active,
                    state: if active {
                        MediaState::Sharing
                    } else {
                        MediaState::Lobby
                    },
                    summary: Some(summary),
                    message: if active {
                        "Live screen · view only"
                    } else {
                        "Waiting for the host to share"
                    }
                    .into(),
                    ..Default::default()
                });
            }
            if active && matches!(scenario, "viewer" | "source") {
                self.image = Some(handle.clone());
                self.last_frame = Some(frame.clone());
            } else {
                self.image = None;
                self.last_frame = None;
            }
            if scenario == "source" {
                self.state.host.as_mut().unwrap().state = MediaState::Lobby;
            }
        }
    }
}
use iced::advanced::widget::{Id, Operation, operation::Outcome, operation::Scrollable};
use iced::{Element, Rectangle, Task, Vector};
use std::{path::PathBuf, sync::Arc};
#[derive(Debug, Clone)]
enum Msg {
    App(ui::Message),
    Tick,
    Texts(Vec<serde_json::Value>),
    Window(Option<iced::window::Id>),
    Image(iced::window::Screenshot),
}
struct Texts {
    rows: Vec<serde_json::Value>,
    clip: Rectangle,
    translation: Vector,
    next: Option<(Rectangle, Vector)>,
}
impl Default for Texts {
    fn default() -> Self {
        Self {
            rows: vec![],
            clip: Rectangle::new(iced::Point::ORIGIN, iced::Size::new(100000.0, 100000.0)),
            translation: Vector::ZERO,
            next: None,
        }
    }
}
impl Operation<Vec<serde_json::Value>> for Texts {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Vec<serde_json::Value>>)) {
        let old = (self.clip, self.translation);
        if let Some((clip, translation)) = self.next.take() {
            self.clip = clip;
            self.translation = translation;
        }
        operate(self);
        self.clip = old.0;
        self.translation = old.1;
    }
    fn scrollable(
        &mut self,
        _id: Option<&Id>,
        bounds: Rectangle,
        _content: Rectangle,
        translation: Vector,
        _state: &mut dyn Scrollable,
    ) {
        let bounds = bounds - self.translation;
        let clip = self.clip.intersection(&bounds).unwrap_or_default();
        self.next = Some((clip, self.translation + translation));
    }
    fn text(&mut self, _id: Option<&Id>, bounds: Rectangle, text: &str) {
        let b = bounds - self.translation;
        let c = self.clip;
        self.rows.push(serde_json::json!({"text":text,"bounds":[b.x,b.y,b.width,b.height],"clip":[c.x,c.y,c.width,c.height]}));
    }
    fn finish(&self) -> Outcome<Vec<serde_json::Value>> {
        Outcome::Some(self.rows.clone())
    }
}
struct Probe {
    app: ui::App,
    scenario: String,
    out: PathBuf,
    active: bool,
    frame: Arc<lancast_media::RgbaFrame>,
    handle: iced::widget::image::Handle,
    request: u64,
}
impl Probe {
    fn new() -> Self {
        let out = PathBuf::from(
            std::env::var_os("LANCAST_DISPLAY_OUTPUT").expect("explicit fixture output"),
        )
        .canonicalize()
        .unwrap();
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../.build/gui-walkthrough")
            .canonicalize()
            .unwrap();
        assert!(out.starts_with(root));
        let args: Vec<_> = std::env::args_os().collect();
        let profile = args
            .windows(2)
            .find(|pair| pair[0] == "--data-dir")
            .map(|pair| PathBuf::from(&pair[1]))
            .expect("explicit fixture profile");
        assert_eq!(
            profile,
            out.join("profile"),
            "Never use the default profile"
        );
        if profile.exists() {
            assert!(profile.canonicalize().unwrap().starts_with(&out));
        }
        assert_eq!(std::env::var("XDG_SESSION_TYPE").as_deref(), Ok("x11"));
        assert!(std::env::var_os("WAYLAND_DISPLAY").is_none());
        let scenario =
            std::env::var("LANCAST_DISPLAY_SCENARIO").unwrap_or_else(|_| "welcome".into());
        let mut pixels = Vec::new();
        for y in 0..720 {
            for x in 0..1280 {
                let color = if x < 12 || y < 12 || x >= 1268 || y >= 708 {
                    [240, 180, 20, 255]
                } else {
                    [20, 145, 180, 255]
                };
                pixels.extend_from_slice(&color);
            }
        }
        let handle = iced::widget::image::Handle::from_rgba(1280, 720, pixels.clone());
        let frame = Arc::new(lancast_media::RgbaFrame {
            width: 1280,
            height: 720,
            pixels: Arc::from(pixels),
            received: std::time::Instant::now(),
            decoded_number: 1,
        });
        let mut app = ui::App::new();
        app.fixture_start(&scenario);
        app.fixture_apply(&scenario, true, &handle, &frame);
        Self {
            app,
            scenario,
            out,
            active: true,
            frame,
            handle,
            request: 0,
        }
    }
    fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Tick => {
                let task = self.app.update(ui::Message::Tick).map(Msg::App);
                self.app
                    .fixture_apply(&self.scenario, self.active, &self.handle, &self.frame);
                let request = self.out.join("query");
                if let Ok(raw) = std::fs::read_to_string(&request) {
                    self.request = raw.trim().parse().unwrap();
                    std::fs::remove_file(request).unwrap();
                    return Task::batch([
                        task,
                        iced::advanced::widget::operate(Texts::default()).map(Msg::Texts),
                        iced::window::latest().map(Msg::Window),
                    ]);
                }
                task
            }
            Msg::Texts(rows) => {
                std::fs::write(
                    self.out.join("texts.json"),
                    serde_json::to_vec(&serde_json::json!({"request":self.request,"rows":rows}))
                        .unwrap(),
                )
                .unwrap();
                Task::none()
            }
            Msg::Window(Some(id)) => iced::window::screenshot(id).map(Msg::Image),
            Msg::Image(s) => {
                std::fs::write(self.out.join("image.rgba"), &s.rgba).unwrap();
                std::fs::write(self.out.join("image.json"),serde_json::to_vec(&serde_json::json!({"request":self.request,"width":s.size.width,"height":s.size.height,"scale":s.scale_factor})).unwrap()).unwrap();
                Task::none()
            }
            Msg::App(m) => {
                use std::io::Write;
                let name = match &m {
                    ui::Message::Stop => {
                        self.active = false;
                        "stop"
                    }
                    ui::Message::Leave => {
                        self.active = false;
                        "leave"
                    }
                    ui::Message::GoLive => "broadcast",
                    ui::Message::Fullscreen => "fullscreen",
                    ui::Message::Escape => "escape",
                    ui::Message::Zoom(_) => "zoom",
                    ui::Message::Fit => "fit",
                    ui::Message::Nav(_) => "navigation",
                    ui::Message::EndPrompt => "end-prompt",
                    ui::Message::QuitConfirmed => "quit",
                    _ => "other",
                };
                let mut f = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(self.out.join("actions.log"))
                    .unwrap();
                writeln!(f, "{name}").unwrap();
                self.app.update(m).map(Msg::App)
            }
            _ => Task::none(),
        }
    }
    fn view(&self) -> Element<'_, Msg> {
        self.app.view().map(Msg::App)
    }
}
fn main() -> iced::Result {
    iced::application(Probe::new, Probe::update, Probe::view)
        .title(|_: &Probe| branding::display_name())
        .theme(iced::Theme::Dark)
        .window(branding::window_settings())
        .subscription(|_| {
            iced::Subscription::batch([
                iced::time::every(timing::UI_TICK).map(|_| Msg::Tick),
                iced::window::close_requests().map(|_| Msg::App(ui::Message::CloseRequested)),
                iced::event::listen_with(|event, _, _| match event {
                    iced::Event::Window(iced::window::Event::Resized(size)) => {
                        Some(Msg::App(ui::Message::Viewport(size)))
                    }
                    iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                        key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Tab),
                        modifiers,
                        ..
                    }) => Some(Msg::App(ui::Message::Focus(modifiers.shift()))),
                    iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                        key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
                        ..
                    }) => Some(Msg::App(ui::Message::Escape)),
                    _ => None,
                }),
            ])
        })
        .run()
}
