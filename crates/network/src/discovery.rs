use anyhow::Result;
use lancast_core::{SessionSummary, scope::LanScope};
use lancast_protocol::SERVICE_TYPE;
use mdns_sd::{IfKind, ServiceDaemon, ServiceEvent, ServiceInfo};
use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddrV4},
};
#[derive(Debug, Clone)]
pub struct FoundSession {
    pub key: String,
    pub title: String,
    pub endpoint: String,
    pub locked: bool,
}
pub struct Discovery {
    daemon: ServiceDaemon,
    events: mdns_sd::Receiver<ServiceEvent>,
    advertised: Option<String>,
    pub found: HashMap<String, FoundSession>,
    scope: LanScope,
}
impl Discovery {
    pub fn new(scope: LanScope) -> Result<Self> {
        let daemon = ServiceDaemon::new()?;
        daemon.disable_interface(IfKind::All)?;
        daemon.enable_interface(IfKind::Addr(IpAddr::V4(scope.address)))?;
        daemon.disable_interface(IfKind::IPv6)?;
        let events = daemon.browse(SERVICE_TYPE)?;
        Ok(Self {
            daemon,
            events,
            advertised: None,
            found: HashMap::new(),
            scope,
        })
    }
    pub fn advertise(&mut self, s: &SessionSummary, port: u16) -> Result<()> {
        let instance = format!("LANCast-{}", s.id.0.simple());
        let host = format!("lancast-{}.local.", s.id.0.simple());
        let mut props = HashMap::new();
        props.insert("version".to_owned(), "2".to_owned());
        let mut title = s.config.title.clone();
        while title.len() > 160 {
            title.pop();
        }
        props.insert("title".to_owned(), title);
        props.insert("locked".to_owned(), s.locked.to_string());
        props.insert("state".to_owned(), format!("{:?}", s.state));
        props.insert("approval".to_owned(), s.config.approval.to_string());
        props.insert("code".to_owned(), s.code_required.to_string());
        let mut info = ServiceInfo::new(
            SERVICE_TYPE,
            &instance,
            &host,
            IpAddr::V4(self.scope.address),
            port,
            props,
        )?;
        info.set_interfaces(vec![IfKind::Addr(IpAddr::V4(self.scope.address))]);
        self.advertised = Some(info.get_fullname().into());
        self.daemon.register(info)?;
        Ok(())
    }
    pub fn remove_advertisement(&mut self) {
        if let Some(name) = self.advertised.take() {
            let _ = self.daemon.unregister(&name);
        }
    }
    pub fn poll(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                ServiceEvent::ServiceResolved(info) => {
                    let state = info.get_property_val_str("state").unwrap_or("");
                    if info.get_property_val_str("version") != Some("2")
                        || !matches!(state, "Lobby" | "Sharing" | "Paused")
                    {
                        continue;
                    }
                    if let Some(ip) = info
                        .get_addresses_v4()
                        .into_iter()
                        .find(|ip| self.scope.contains(*ip))
                    {
                        let key = info.get_fullname().to_owned();
                        self.found.insert(
                            key.clone(),
                            FoundSession {
                                key,
                                title: info
                                    .get_property_val_str("title")
                                    .unwrap_or("LANCast session")
                                    .chars()
                                    .filter(|c| !c.is_control())
                                    .take(100)
                                    .collect(),
                                endpoint: SocketAddrV4::new(ip, info.get_port()).to_string(),
                                locked: info.get_property_val_str("locked") == Some("true"),
                            },
                        );
                    }
                }
                ServiceEvent::ServiceRemoved(_, name) => {
                    self.found.remove(&name);
                }
                _ => {}
            }
        }
    }
}
impl Drop for Discovery {
    fn drop(&mut self) {
        self.remove_advertisement();
        let _ = self.daemon.stop_browse(SERVICE_TYPE);
        let _ = self.daemon.shutdown();
    }
}
