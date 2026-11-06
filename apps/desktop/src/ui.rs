use crate::backend::{Backend, Command, Snapshot};
use iced::{
    Color, Element, Length, Task, alignment,
    widget::{
        self, button, checkbox, column, container, image, pick_list, row, scrollable, slider,
        space, text, text_input,
    },
};
use lancast_core::{
    MAX_PARTICIPANTS, MediaState, ParticipantId, ParticipantStatus, Quality, SessionConfig,
    scope::LanScope,
};
use lancast_media::{RgbaFrame, Source};
use std::{path::PathBuf, sync::Arc, time::Duration};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Welcome,
    Host,
    Browse,
    Viewer,
    Source,
    History,
    Settings,
}
#[derive(Debug, Clone, Copy)]
pub enum Field {
    Username,
    Password,
    NewPassword,
    Title,
    Description,
    Cap,
    Endpoint,
    Name,
    Code,
    WindowId,
    ExportPath,
}
#[derive(Clone)]
pub enum Message {
    Tick,
    Viewport(iced::Size),
    Focus(bool),
    Escape,
    Nav(Page),
    Edit(Field, String),
    Select(LanScope),
    Quality(Quality),
    Approval(bool),
    UseCode(bool),
    Cursor(bool),
    HostAction,
    Create,
    PreviewDesktop,
    PreviewWindow,
    GoLive,
    Pause,
    Resume,
    Stop,
    EndPrompt,
    EndConfirmed,
    Cancel,
    Lock(bool),
    Approve(ParticipantId),
    Reject(ParticipantId),
    Remove(ParticipantId),
    Inspect,
    Trust,
    Join,
    Leave,
    Found(String),
    Logout,
    PasswordChange,
    Refresh,
    Export,
    Retention(u32),
    DeletePrompt,
    DeleteConfirmed,
    Zoom(f32),
    Fit,
    Fullscreen,
    Window(Option<iced::window::Id>),
    CloseRequested,
    QuitConfirmed,
}
impl std::fmt::Debug for Message {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LANCast UI action (values redacted)")
    }
}
pub struct App {
    backend: Backend,
    state: Snapshot,
    page: Page,
    username: String,
    password: String,
    new_password: String,
    title: String,
    description: String,
    cap: String,
    quality: Quality,
    approval: bool,
    use_code: bool,
    cursor: bool,
    endpoint: String,
    name: String,
    code: String,
    window_id: String,
    export_path: String,
    image: Option<image::Handle>,
    last_frame: Option<Arc<RgbaFrame>>,
    zoom: f32,
    fullscreen: bool,
    confirm: Option<&'static str>,
    closing: bool,
    local_notice: String,
    viewport: iced::Size,
}
fn x11_window_id(value: &str) -> Option<u64> {
    let value = value.trim();
    let id = if let Some(hex) = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
    {
        u32::from_str_radix(hex, 16).ok()?
    } else {
        value.parse::<u32>().ok()?
    };
    (id != 0).then_some(u64::from(id))
}

impl App {
    pub fn new() -> Self {
        let mut args = std::env::args().skip(1);
        let mut dir = None;
        while let Some(arg) = args.next() {
            if arg == "--data-dir" {
                dir = args.next().map(PathBuf::from);
            }
        }
        Self {
            backend: Backend::launch(dir),
            state: Snapshot::default(),
            page: Page::Welcome,
            username: String::new(),
            password: String::new(),
            new_password: String::new(),
            title: String::new(),
            description: String::new(),
            cap: "5".into(),
            quality: Quality::Balanced,
            approval: true,
            use_code: false,
            cursor: true,
            endpoint: String::new(),
            name: String::new(),
            code: String::new(),
            window_id: String::new(),
            export_path: String::new(),
            image: None,
            last_frame: None,
            zoom: 1.0,
            fullscreen: false,
            confirm: None,
            closing: false,
            local_notice: String::new(),
            viewport: iced::Size::new(1180.0, 780.0),
        }
    }
    fn send(&mut self, cmd: Command) {
        self.local_notice.clear();
        if self.backend.commands.try_send(cmd).is_err() {
            self.local_notice = "LANCast is busy. Please try again.".into();
        }
    }
    pub fn update(&mut self, msg: Message) -> Task<Message> {
        match msg {
            Message::Viewport(size) => self.viewport = size,
            Message::Focus(backward) => {
                return if backward {
                    widget::operation::focus_previous()
                } else {
                    widget::operation::focus_next()
                };
            }
            Message::Escape => {
                if self.fullscreen {
                    self.fullscreen = false;
                    return iced::window::latest().map(Message::Window);
                }
                self.confirm = None;
            }
            Message::Tick => {
                self.state = self.backend.state.borrow_and_update().clone();
                if self.export_path.is_empty() && !self.state.data_dir.is_empty() {
                    self.export_path = format!("{}/attendance.csv", self.state.data_dir);
                }
                if self.state.quit {
                    return iced::exit();
                }
                let frame = self.backend.frames.borrow_and_update().clone();
                let visible = self.state.preview
                    || self
                        .state
                        .host
                        .as_ref()
                        .is_some_and(|h| h.state == MediaState::Sharing)
                    || self
                        .state
                        .viewer
                        .as_ref()
                        .is_some_and(|v| v.admitted && v.state == MediaState::Sharing);
                if let Some(f) =
                    frame.filter(|f| visible && f.received.elapsed() < Duration::from_secs(2))
                {
                    if self.last_frame.as_ref().is_none_or(|p| !Arc::ptr_eq(p, &f)) {
                        self.image = Some(image::Handle::from_rgba(
                            f.width,
                            f.height,
                            f.pixels.to_vec(),
                        ));
                        self.last_frame = Some(f);
                    }
                } else {
                    self.image = None;
                    self.last_frame = None;
                }
                if self.state.viewer.as_ref().is_some_and(|v| !v.finished)
                    && self.page == Page::Browse
                {
                    self.page = Page::Viewer;
                }
                if self.state.viewer.as_ref().is_some_and(|v| v.finished)
                    && self.page == Page::Viewer
                {
                    self.page = Page::Browse;
                }
            }
            Message::Nav(page) => {
                self.page = page;
                self.local_notice.clear();
            }
            Message::Edit(field, value) => match field {
                Field::Username => self.username = value,
                Field::Password => self.password = value,
                Field::NewPassword => self.new_password = value,
                Field::Title => self.title = value,
                Field::Description => self.description = value,
                Field::Cap => self.cap = value,
                Field::Endpoint => self.endpoint = value,
                Field::Name => self.name = value,
                Field::Code => self.code = value,
                Field::WindowId => self.window_id = value,
                Field::ExportPath => self.export_path = value,
            },
            Message::Select(s) => self.send(Command::Select(s)),
            Message::Quality(q) => self.quality = q,
            Message::Approval(a) => self.approval = a,
            Message::UseCode(c) => self.use_code = c,
            Message::Cursor(c) => self.cursor = c,
            Message::HostAction => {
                let username = self.username.clone();
                let password = std::mem::take(&mut self.password);
                self.send(if self.state.has_admin {
                    Command::Login { username, password }
                } else {
                    Command::Setup { username, password }
                });
            }
            Message::Create => match self.cap.parse::<usize>() {
                Ok(max_participants) if (1..=MAX_PARTICIPANTS).contains(&max_participants) => self
                    .send(Command::Create {
                        config: SessionConfig {
                            title: self.title.clone(),
                            description: self.description.clone(),
                            max_participants,
                            approval: self.approval,
                            quality: self.quality,
                        },
                        code: self.use_code,
                    }),
                _ => {
                    self.local_notice =
                        format!("Enter a participant limit from 1 to {MAX_PARTICIPANTS}.")
                }
            },
            Message::PreviewDesktop => self.send(Command::Preview(Source::Desktop, self.cursor)),
            Message::PreviewWindow => {
                if lancast_media::uses_portal() {
                    self.send(Command::Preview(Source::Window(0), self.cursor));
                } else if let Some(id) = x11_window_id(&self.window_id) {
                    self.send(Command::Preview(Source::Window(id), self.cursor));
                } else {
                    self.local_notice =
                        "Enter a valid X11 window ID (decimal or 0x hexadecimal).".into();
                }
            }
            Message::GoLive => {
                self.send(Command::GoLive);
                self.page = Page::Host;
            }
            Message::Pause => self.send(Command::Pause),
            Message::Resume => self.send(Command::Resume),
            Message::Stop => self.send(Command::StopSharing),
            Message::EndPrompt => self.confirm = Some("end"),
            Message::EndConfirmed => {
                self.send(Command::End);
                self.confirm = None;
            }
            Message::Cancel => self.confirm = None,
            Message::Lock(v) => self.send(Command::Lock(v)),
            Message::Approve(id) => self.send(Command::Approve(id)),
            Message::Reject(id) => self.send(Command::Reject(id)),
            Message::Remove(id) => self.send(Command::Remove(id)),
            Message::Inspect => self.send(Command::Inspect {
                endpoint: self.endpoint.clone(),
            }),
            Message::Trust => self.send(Command::Trust),
            Message::Join => {
                self.image = None;
                self.last_frame = None;
                let code = std::mem::take(&mut self.code);
                self.send(Command::Join {
                    endpoint: self.endpoint.clone(),
                    name: self.name.clone(),
                    code,
                });
            }
            Message::Leave => {
                self.send(Command::Leave);
                self.page = Page::Browse;
                self.image = None;
                self.last_frame = None;
            }
            Message::Found(endpoint) => {
                self.endpoint = endpoint;
                self.page = Page::Browse;
                self.send(Command::Inspect {
                    endpoint: self.endpoint.clone(),
                });
            }
            Message::Logout => self.send(Command::Logout),
            Message::PasswordChange => {
                let current = std::mem::take(&mut self.password);
                let new = std::mem::take(&mut self.new_password);
                self.send(Command::ChangePassword { current, new });
            }
            Message::Retention(days) => self.send(Command::Retention(days)),
            Message::Refresh => self.send(Command::Refresh),
            Message::Export => self.send(Command::Export(PathBuf::from(&self.export_path))),
            Message::DeletePrompt => self.confirm = Some("delete"),
            Message::DeleteConfirmed => {
                self.send(Command::DeleteHistory);
                self.confirm = None;
            }
            Message::Zoom(v) => self.zoom = v,
            Message::Fit => self.zoom = 1.0,
            Message::Fullscreen => {
                self.fullscreen = !self.fullscreen;
                return iced::window::latest().map(Message::Window);
            }
            Message::Window(id) => {
                if let Some(id) = id {
                    return iced::window::set_mode(
                        id,
                        if self.fullscreen {
                            iced::window::Mode::Fullscreen
                        } else {
                            iced::window::Mode::Windowed
                        },
                    );
                }
            }
            Message::CloseRequested => {
                if self.state.host.is_some()
                    || self.state.viewer.as_ref().is_some_and(|v| !v.finished)
                    || self.state.busy
                {
                    self.confirm = Some("quit");
                } else {
                    self.closing = true;
                    self.send(Command::Quit);
                }
            }
            Message::QuitConfirmed => {
                self.confirm = None;
                self.closing = true;
                self.send(Command::Quit);
            }
        }
        Task::none()
    }
    pub fn view(&self) -> Element<'_, Message> {
        // An opaque media canvas also invalidates the whole pane when imagery
        // appears/disappears, clearing fractional image-edge damage on tiny-skia.
        let show_content = self.confirm.is_none() && !self.closing;
        let media_background = show_content
            && self.image.is_some()
            && matches!(self.page, Page::Viewer | Page::Source);
        let background = if media_background {
            Color::from_rgb8(14, 18, 28)
        } else {
            Color::from_rgb8(41, 42, 43)
        };
        if show_content && self.fullscreen && self.page == Page::Viewer {
            return container(self.viewer())
                .padding(16)
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(background.into()),
                    ..Default::default()
                })
                .into();
        }

        let mut nav = column![
            row![
                image(crate::branding::image()).width(38).height(38),
                text(lancast_core::APP_NAME)
                    .size(27)
                    .color(crate::branding::accent())
            ]
            .spacing(10)
            .align_y(alignment::Vertical::Center),
            text(if cfg!(feature = "viewer-only") {
                "VIEWER · VIEW ONLY"
            } else {
                "LOCAL SCREEN SHARING"
            })
            .size(11),
            space().height(28),
            nav_button("Welcome", Page::Welcome, self.page),
            nav_button("Join a session", Page::Browse, self.page)
        ]
        .spacing(8);
        if !cfg!(feature = "viewer-only") {
            nav = nav.push(nav_button("Host session", Page::Host, self.page));
        }
        if self.state.viewer.is_some() {
            nav = nav.push(nav_button("Viewer", Page::Viewer, self.page));
        }
        nav = nav
            .push(space().height(Length::Fill))
            .push(nav_button("History & attendance", Page::History, self.page))
            .push(nav_button(
                "Settings & diagnostics",
                Page::Settings,
                self.page,
            ))
            .push(space().height(16))
            .push(
                text(if cfg!(feature = "viewer-only") {
                    "Viewer-only installation"
                } else {
                    "Host & viewer installation"
                })
                .size(12),
            )
            .push(
                text(format!(
                    "v{} · LAN development build",
                    env!("CARGO_PKG_VERSION")
                ))
                .size(11),
            );
        let nav: Element<'_, Message> = if self.viewport.height < 620.0 {
            scrollable(nav).height(Length::Fill).into()
        } else {
            nav.into()
        };
        let sidebar = container(nav)
            .padding(24)
            .width(226)
            .height(Length::Fill)
            .style(|_| container::Style {
                background: Some(Color::from_rgb8(18, 25, 38).into()),
                ..Default::default()
            });
        let content: Element<'_, Message> = if self.closing {
            column![
                text("Closing LANCast…").size(28),
                text("Releasing capture, connections, discovery and local records.")
            ]
            .spacing(12)
            .into()
        } else if let Some(confirm) = self.confirm {
            self.confirm_view(confirm)
        } else {
            match self.page {
                Page::Welcome => self.welcome(),
                Page::Host => self.host(),
                Page::Browse => self.browse(),
                Page::Viewer => self.viewer(),
                Page::Source => self.source(),
                Page::History => self.history(),
                Page::Settings => self.settings(),
            }
        };
        let mut body = column![].spacing(16);
        if self.state.preview
            || self
                .state
                .host
                .as_ref()
                .is_some_and(|h| matches!(h.state, MediaState::Sharing | MediaState::Paused))
        {
            body = body.push(
                container(
                    row![
                        text(if self.state.preview {
                            "Local source preview is active"
                        } else {
                            "Host screen session is active"
                        }),
                        button("Stop sharing / release source")
                            .style(button::danger)
                            .on_press(Message::Stop)
                    ]
                    .spacing(12)
                    .wrap(),
                )
                .padding(10)
                .style(container::rounded_box),
            );
        }
        // Give compact pages natural height instead of compressing buttons to zero.
        // The capture Stop control above stays outside this scrolling region.
        let content = if self.compact() {
            scrollable(content).height(Length::Fill).into()
        } else {
            content
        };
        body = body.push(content);
        if !self.state.notice.is_empty() {
            body = body.push(
                container(text(&self.state.notice).size(14))
                    .padding(12)
                    .style(container::rounded_box),
            );
        }
        if !self.local_notice.is_empty() {
            body = body.push(text(&self.local_notice).color(Color::from_rgb8(255, 194, 125)));
        }
        row![
            sidebar,
            container(body)
                .padding(30)
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(background.into()),
                    ..Default::default()
                })
        ]
        .into()
    }
    fn compact(&self) -> bool {
        self.viewport.width < 900.0 || self.viewport.height < 720.0
    }
    fn picture_height(&self) -> Length {
        if self.compact() {
            Length::Fixed(240.0)
        } else {
            Length::Fill
        }
    }
    fn list_height(&self) -> Length {
        if self.compact() {
            Length::Shrink
        } else {
            Length::Fill
        }
    }
    fn welcome(&self) -> Element<'_, Message> {
        let mut c=column![text("Share your screen. Stay on your LAN.").size(32),text("Host a local presentation or join as a named viewer. Your computer stays in your control.").size(17),space().height(24),text("Join a session").size(22),text("Find a host on your selected LAN, compare their identity, and request admission."),button("Find a session").padding([12,20]).on_press(Message::Nav(Page::Browse))].spacing(14).max_width(760);
        if !cfg!(feature = "viewer-only") {
            c = c
                .push(space().height(18))
                .push(text("Host a session").size(22))
                .push(text(
                    "Log in locally, open a lobby, then choose when and what to share.",
                ))
                .push(
                    button("Host session")
                        .padding([12, 20])
                        .on_press(Message::Nav(Page::Host)),
                );
        }
        c.push(space().height(24))
            .push(
                text("No internet account · Encrypted LAN connections · View-only participants")
                    .size(13),
            )
            .into()
    }
    fn adapter(&self) -> Element<'_, Message> {
        column![text("LAN adapter").size(14),pick_list(self.state.scopes.clone(),self.state.selected.clone(),Message::Select).placeholder("Choose Ethernet or Wi-Fi").width(Length::Fill),text(if self.state.scopes.is_empty(){"No supported private LAN address is available. Connect Ethernet or Wi-Fi, then refresh."}else{"Only the selected adapter and directly connected private IPv4 subnet are used."}).size(12),button("Refresh adapters").on_press(Message::Refresh)].spacing(8).into()
    }
    fn host(&self) -> Element<'_, Message> {
        if cfg!(feature = "viewer-only") {
            return text("Hosting is disabled in this installation.").into();
        }
        if !self.state.authenticated {
            return column![text(if self.state.has_admin{"Administrator login"}else{"Set up your local administrator"}).size(30),text(if self.state.has_admin{"Use the account created on this installation."}else{"Choose a username and a password of at least 12 bytes. There is no default password or online password recovery."}),self.input("Username",&self.username,Field::Username),self.input("Password",&self.password,Field::Password).secure(true),button(if self.state.has_admin{"Log in"}else{"Create administrator"}).padding(12).on_press(Message::HostAction)].spacing(16).max_width(620).into();
        }
        if let Some(s) = &self.state.host {
            let mut c = column![
                row![
                    text(&s.config.title).size(28).width(Length::Fill),
                    text(format!("{:?}", s.state)).size(18)
                ]
                .spacing(12),
                text(format!(
                    "{}:{}",
                    self.state
                        .selected
                        .as_ref()
                        .map(|s| s.address.to_string())
                        .unwrap_or_default(),
                    lancast_core::SIGNALING_PORT
                )),
                text(format!(
                    "{} of {} admitted · {}",
                    s.admitted, s.config.max_participants, s.config.quality
                )),
                text("Compare this fingerprint with viewers before they approve this host:")
                    .size(13),
                text(&self.state.fingerprint).size(14)
            ]
            .spacing(12);
            if let Some(code) = &self.state.code {
                c = c.push(text(format!("Session access code: {code}")));
            }
            let mut controls = row![].spacing(10);
            match s.state {
                MediaState::Lobby => {
                    controls = controls.push(
                        button("Select source & preview")
                            .padding(10)
                            .on_press(Message::Nav(Page::Source)),
                    )
                }
                MediaState::Sharing => {
                    controls = controls
                        .push(button("Pause").padding(10).on_press(Message::Pause))
                        .push(button("Stop sharing").padding(10).on_press(Message::Stop))
                }
                MediaState::Paused => {
                    controls = controls
                        .push(button("Resume").padding(10).on_press(Message::Resume))
                        .push(button("Stop sharing").padding(10).on_press(Message::Stop))
                }
                _ => {}
            }
            controls = controls
                .push(
                    button(if s.locked {
                        "Unlock admission"
                    } else {
                        "Lock admission"
                    })
                    .padding(10)
                    .on_press(Message::Lock(!s.locked)),
                )
                .push(
                    button("End session")
                        .padding(10)
                        .style(button::danger)
                        .on_press(Message::EndPrompt),
                );
            c = c
                .push(controls.wrap())
                .push(text("Participants").size(22))
                .push(
                text("Computer name and OS are reported by each viewer. Names are self-reported.")
                    .size(12),
            );
            let mut people = column![].spacing(10);
            for p in &self.state.participants {
                let short = p.id.0.simple().to_string();
                let mut item = row![
                    column![
                        text(format!("{} · {}", p.name, &short[..6])).size(17),
                        text(format!(
                            "{} · {} · {} · {:?}",
                            p.computer, p.ip, p.os, p.status
                        ))
                        .size(12),
                        text(
                            p.joined
                                .with_timezone(&chrono::Local)
                                .format("Joined %H:%M:%S")
                                .to_string()
                        )
                        .size(11)
                    ]
                    .spacing(3)
                    .width(Length::Fill)
                ]
                .spacing(8)
                .align_y(alignment::Vertical::Center);
                if p.status == ParticipantStatus::Pending {
                    item = item
                        .push(button("Approve").on_press(Message::Approve(p.id)))
                        .push(
                            button("Reject")
                                .style(button::secondary)
                                .on_press(Message::Reject(p.id)),
                        );
                } else if matches!(
                    p.status,
                    ParticipantStatus::Connected | ParticipantStatus::Reconnecting
                ) {
                    item = item.push(
                        button("Remove")
                            .style(button::danger)
                            .on_press(Message::Remove(p.id)),
                    );
                }
                people = people.push(container(item).padding(10).style(container::rounded_box));
            }
            if self.state.participants.is_empty() {
                people = people.push(text(
                    "No join requests yet. Share the LAN address with viewers.",
                ));
            }
            c.push(scrollable(people).height(self.list_height())).into()
        } else {
            scrollable(
                column![
                    text("Open a session lobby").size(30),
                    self.adapter(),
                    self.input("Session title", &self.title, Field::Title),
                    self.input(
                        "Description (optional)",
                        &self.description,
                        Field::Description
                    ),
                    row![
                        column![
                            text(format!("Participant limit (1–{MAX_PARTICIPANTS})")),
                            self.input("5", &self.cap, Field::Cap)
                        ]
                        .width(200),
                        column![
                            text("Stream profile"),
                            pick_list(Quality::ALL, Some(self.quality), Message::Quality)
                        ]
                    ]
                    .spacing(20)
                    .wrap(),
                    text("The limit is a safety cap, not a measured capacity rating.").size(12),
                    checkbox(self.approval)
                        .label("Require host approval")
                        .on_toggle(Message::Approval),
                    checkbox(self.use_code)
                        .label("Generate a random session access code")
                        .on_toggle(Message::UseCode),
                    button("Create session & open lobby")
                        .padding(12)
                        .on_press(Message::Create),
                    button("Log out")
                        .style(button::secondary)
                        .on_press(Message::Logout)
                ]
                .spacing(16)
                .max_width(780),
            )
            .into()
        }
    }
    fn browse(&self) -> Element<'_, Message> {
        let mut found = column![
            text("Sessions on this LAN").size(22),
            text(&self.state.discovery_status).size(13)
        ]
        .spacing(10);
        for s in &self.state.sessions {
            found = found.push(
                button(text(format!(
                    "{} · {}{}",
                    s.title,
                    s.endpoint,
                    if s.locked { " · Locked" } else { "" }
                )))
                .width(Length::Fill)
                .padding(12)
                .on_press(Message::Found(s.endpoint.clone())),
            );
        }
        if self.state.sessions.is_empty() {
            found=found.push(text("No sessions discovered. Open a host lobby, or connect using its IP address and port."));
        }
        let mut c = column![
            text("Join a session").size(30),
            self.adapter(),
            found,
            widget::rule::horizontal(1),
            text("Connect using IP address and port").size(20),
            self.input("192.168.1.10:47100", &self.endpoint, Field::Endpoint),
            button("Inspect host identity").on_press(Message::Inspect)
        ]
        .spacing(14)
        .max_width(820);
        if let Some(p) = &self.state.pairing {
            c=c.push(text(if p.previous.is_some(){"Host identity changed. Compare both fingerprints before approving again."}else{"First connection: compare this fingerprint with the host screen over a separate trusted channel."}).color(Color::from_rgb8(255,194,125)));
            if let Some(old) = &p.previous {
                c = c.push(text(format!("Previously approved: {old}")).size(13));
            }
            c = c
                .push(text(format!("Presented by {}: {}", p.endpoint, p.fingerprint)).size(14))
                .push(
                    button("Fingerprints match — approve this host")
                        .padding(10)
                        .on_press(Message::Trust),
                );
        }
        c=c.push(self.input("Your full name",&self.name,Field::Name)).push(self.input("Session access code, if required",&self.code,Field::Code).secure(true)).push(button("Request to join").padding(12).on_press(Message::Join)).push(text("Manual IP works when discovery is blocked. It cannot bypass guest Wi-Fi isolation, VLAN boundaries or a blocked direct connection.").size(12));
        scrollable(c).into()
    }
    fn picture<'a>(&'a self, empty: &'a str) -> Element<'a, Message> {
        if let Some(handle) = &self.image {
            let picture = image(handle.clone()).content_fit(iced::ContentFit::Contain);
            if self.zoom > 1.0 {
                let w = self.last_frame.as_ref().map_or(1280, |f| f.width) as f32 * self.zoom;
                scrollable(picture.width(w))
                    .direction(scrollable::Direction::Both {
                        vertical: Default::default(),
                        horizontal: Default::default(),
                    })
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .into()
            } else {
                container(picture.width(Length::Fill).height(Length::Fill))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .into()
            }
        } else {
            container(
                text(empty)
                    .size(22)
                    .width(Length::Fill)
                    .align_x(alignment::Horizontal::Center),
            )
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .style(|_| container::Style {
                background: Some(Color::from_rgb8(11, 15, 24).into()),
                ..Default::default()
            })
            .into()
        }
    }
    fn viewer(&self) -> Element<'_, Message> {
        let Some(v) = &self.state.viewer else {
            return column![
                text("No session joined").size(30),
                button("Browse sessions").on_press(Message::Nav(Page::Browse))
            ]
            .spacing(16)
            .into();
        };
        let title = v
            .summary
            .as_ref()
            .map(|s| s.config.title.as_str())
            .unwrap_or("LANCast viewer");
        let empty = if v.state == MediaState::Sharing && v.admitted {
            "Waiting for fresh screen frames…"
        } else {
            &v.message
        };
        column![
            column![
                text(title).size(24).width(Length::Fill),
                text(&v.message).size(13).width(Length::Fill)
            ]
            .spacing(5),
            container(self.picture(empty)).height(self.picture_height()),
            row![
                button("Fit").on_press(Message::Fit),
                text("Zoom"),
                slider(1.0..=3.0, self.zoom, Message::Zoom).width(150),
                button(if self.fullscreen {
                    "Exit fullscreen"
                } else {
                    "Fullscreen"
                })
                .on_press(Message::Fullscreen),
                button("Leave session")
                    .style(button::danger)
                    .on_press(Message::Leave)
            ]
            .spacing(12)
            .align_y(alignment::Vertical::Center)
            .wrap(),
            text("View only · No keyboard, mouse, clipboard or file access").size(12)
        ]
        .spacing(14)
        .height(Length::Fill)
        .into()
    }
    fn source(&self) -> Element<'_, Message> {
        let mut controls = row![
            button("Select desktop / monitor")
                .padding(10)
                .on_press(Message::PreviewDesktop)
        ]
        .spacing(12);
        if !cfg!(target_os = "windows") {
            controls = controls.push(
                button("Select application window")
                    .padding(10)
                    .on_press(Message::PreviewWindow),
            );
        }
        let mut c = column![
            text("Choose what to share").size(30),
            text(
                "The preview stays on this computer. Check for private content before broadcasting."
            ),
            controls.wrap(),
            checkbox(self.cursor)
                .label("Show pointer in shared content")
                .on_toggle(Message::Cursor)
        ]
        .spacing(14);
        if cfg!(target_os = "linux") && !lancast_media::uses_portal() {
            c = c.push(self.input(
                "X11 window ID (decimal or 0x hexadecimal)",
                &self.window_id,
                Field::WindowId,
            ));
        }
        c = c.push(
            container(self.picture(if self.state.busy {
                "Waiting for source permission…"
            } else {
                "Select a source to start a local preview"
            }))
            .height(self.picture_height()),
        );
        let mut actions = row![
            button("Cancel / release preview").on_press(Message::Stop),
            button("Back to session").on_press(Message::Nav(Page::Host))
        ]
        .spacing(10);
        if self.state.preview && self.image.is_some() {
            actions = actions.push(
                button("Start broadcasting")
                    .padding(12)
                    .on_press(Message::GoLive),
            );
        }
        c.push(actions.wrap()).height(Length::Fill).into()
    }
    fn history(&self) -> Element<'_, Message> {
        let mut entries = column![].spacing(12);
        for h in &self.state.history {
            let started = chrono::DateTime::parse_from_rfc3339(&h.started)
                .map(|time| {
                    time.with_timezone(&chrono::Local)
                        .format("%d %b %Y %H:%M:%S %:z")
                        .to_string()
                })
                .unwrap_or_else(|_| "Unrecognized saved timestamp".into());
            entries = entries.push(
                column![
                    text(&h.title).size(18),
                    text(format!("{} · {} · {}", started, h.status, h.id)).size(12)
                ]
                .spacing(3),
            );
        }
        if self.state.history.is_empty() {
            entries = entries.push(text("No local session history."));
        }
        column![text("History & attendance").size(30),text("Records stay on this computer. Connected durations exclude reconnect gaps; interrupted sessions retain only the last saved duration."),scrollable(entries).height(self.list_height()),self.input("CSV output path",&self.export_path,Field::ExportPath),row![button("Export attendance CSV").padding(10).on_press(Message::Export),button("Refresh").on_press(Message::Refresh),button("Delete local history…").style(button::danger).on_press(Message::DeletePrompt)].spacing(10).wrap()].spacing(16).into()
    }
    fn settings(&self) -> Element<'_, Message> {
        let scope = self
            .state
            .selected
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_else(|| "No adapter selected".into());
        let mut c=column![text("Settings & diagnostics").size(30),text(format!("LANCast {} · Protocol {} · {}",env!("CARGO_PKG_VERSION"),lancast_core::PROTOCOL_VERSION,if cfg!(feature="viewer-only"){"Viewer-only"}else{"Host & viewer"})),text(format!("Network: {scope}")),text(format!("Discovery: {}",self.state.discovery_status)),text("Signaling: pinned TLS 1.3 TCP 47100 · Media: WebRTC DTLS-SRTP, UDP 49152–49215"),text(format!("Capture: {}",self.state.diagnostics.backend)),text("Codec: negotiated VP8 · Capture once, encode once · Per-viewer encrypted RTP"),text(format!("Missing media elements: {}",if self.state.diagnostics.missing.is_empty(){"None detected".into()}else{self.state.diagnostics.missing.join(", ")})),text(format!("Data: {}",self.state.data_dir)),text("A missing frame is cleared after 2 seconds. A stalled connection has an 8-second timeout."),text("Windows and physical multi-device acceptance remain pending. See the offline installer verification report before deployment.").color(Color::from_rgb8(255,194,125))].spacing(14);
        if let Some(error) = &self.state.peer_error {
            c = c.push(text(format!("Latest peer transport error: {error}")));
        }
        if let Some(error) = self
            .state
            .viewer
            .as_ref()
            .and_then(|v| v.last_error.as_ref())
        {
            c = c.push(text(format!("Latest viewer transport error: {error}")));
        }
        if let (Some(fps), Some(mbps)) = (self.state.encoded_fps, self.state.encoded_mbps) {
            c=c.push(text(format!("Observed media: {fps:.1} encoded frames/s · {mbps:.2} Mbps at this process (not end-to-end latency)")));
        }
        c = c
            .push(text(format!(
                "Attendance retention: {}",
                if self.state.retention_days == 0 {
                    "Until manually deleted".into()
                } else {
                    format!("{} days", self.state.retention_days)
                }
            )))
            .push(
                row![
                    button("Keep until deleted").on_press(Message::Retention(0)),
                    button("30 days").on_press(Message::Retention(30)),
                    button("90 days").on_press(Message::Retention(90))
                ]
                .spacing(10),
            );
        if self.state.authenticated {
            c = c
                .push(widget::rule::horizontal(1))
                .push(text("Change local administrator password").size(20))
                .push(
                    self.input("Current password", &self.password, Field::Password)
                        .secure(true),
                )
                .push(
                    self.input(
                        "New password (12–256 bytes)",
                        &self.new_password,
                        Field::NewPassword,
                    )
                    .secure(true),
                )
                .push(button("Change password").on_press(Message::PasswordChange));
        }
        scrollable(c).into()
    }
    fn confirm_view(&self, kind: &str) -> Element<'_, Message> {
        let (title, detail, label, msg) = match kind {
            "end" => (
                "End this session?",
                "Capture will stop and every viewer's admission credential will be revoked.",
                "End session",
                Message::EndConfirmed,
            ),
            "delete" => (
                "Delete local history?",
                "All saved session and participant attendance records will be removed. Export first if you need a copy.",
                "Delete history",
                Message::DeleteConfirmed,
            ),
            _ => (
                "Close LANCast?",
                "Any hosted session will end. Capture and viewer connections will close before the app exits.",
                "End / leave & close",
                Message::QuitConfirmed,
            ),
        };
        column![
            text(title).size(30),
            text(detail),
            row![
                button(label)
                    .padding(12)
                    .style(button::danger)
                    .on_press(msg),
                button("Cancel").padding(12).on_press(Message::Cancel)
            ]
            .spacing(12)
        ]
        .spacing(20)
        .max_width(700)
        .into()
    }
    fn input<'a>(
        &self,
        label: &'a str,
        value: &'a str,
        field: Field,
    ) -> text_input::TextInput<'a, Message> {
        text_input(label, value)
            .padding(12)
            .on_input(move |s| Message::Edit(field, s))
    }
}
fn nav_button(label: &'static str, page: Page, active: Page) -> widget::Button<'static, Message> {
    button(label)
        .width(Length::Fill)
        .padding([10, 12])
        .style(if page == active {
            button::primary
        } else {
            button::text
        })
        .on_press(Message::Nav(page))
}

#[cfg(test)]
mod tests {
    #[test]
    fn x11_resource_ids_accept_standard_hex_and_decimal_but_never_root_default() {
        assert_eq!(super::x11_window_id(" 0xe00020 "), Some(14680096));
        assert_eq!(super::x11_window_id("14680096"), Some(14680096));
        for invalid in ["0", "0x0", "-1", "0x100000000", "not a window"] {
            assert_eq!(super::x11_window_id(invalid), None);
        }
    }
}
