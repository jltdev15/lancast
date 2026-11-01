//! Opt-in physical tests. The user operates GNOME; this code never locks/sleeps
//! the computer, changes permissions, or injects synthetic desktop state.
use super::*;

#[allow(dead_code)]
#[path = "../examples/wayland_observer.rs"]
mod display_observer;

fn record(path: &std::path::Path, value: serde_json::Value) {
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .unwrap();
    writeln!(file, "{value}").unwrap();
    file.sync_data().unwrap();
    println!("PHYSICAL {value}");
}

fn snapshot(f: &Fixture) -> serde_json::Value {
    serde_json::json!({
        "utc":chrono::Utc::now().to_rfc3339(),
        "host_state":f.host.state.host.as_ref().map(|h|format!("{:?}",h.state)),
        "capture":f.host.capture.is_some(),
        "capture_pending":f.host.capture_task.is_some(),
        "preview":f.host.state.preview,
        "encoded":f.host.encoded_rx.borrow().is_some(),
        "host_image":f.host.output.borrow().is_some(),
        "viewer_image":f.viewer.output.borrow().is_some(),
        "notice":f.host.state.notice,
    })
}

#[tokio::test]
#[ignore = "interactive real GNOME permission revocation/lock/suspend; opt in explicitly"]
async fn portal_revocation_lock_and_suspend() {
    assert_eq!(std::env::var("LANCAST_PHYSICAL_TEST").as_deref(), Ok("1"));
    assert!(lancast_media::uses_portal());
    let case = std::env::var("LANCAST_PHYSICAL_CASE").unwrap();
    assert!(["revocation", "paused-revocation", "lock", "suspend"].contains(&case.as_str()));
    let out = PathBuf::from(std::env::var_os("LANCAST_PHYSICAL_OUTPUT").unwrap())
        .canonicalize()
        .unwrap();
    let project = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    assert!(out.starts_with(project.join(".build/physical-ubuntu")));
    let events = out.join(format!("{case}.jsonl"));
    let requested = out.join(format!("{case}.action-requested"));
    let completed = out.join(format!("{case}.action-complete"));
    assert!(
        !events.exists() && !completed.exists(),
        "Use a fresh output directory"
    );
    let mut f = Fixture::new().await;
    f.pair().await;
    f.request("Ubuntu viewer").await;
    f.admit("Ubuntu viewer").await;
    record(
        &events,
        serde_json::json!({"event":"choose-source","case":case,"source_title":"LANCast GUI walkthrough source","utc":chrono::Utc::now().to_rfc3339()}),
    );
    f.host
        .command(Command::Preview(Source::Window(0), true))
        .await
        .unwrap();
    f.until("physical portal preview", 180, |s| s.host.state.preview)
        .await;
    assert!(
        f.viewer.output.borrow().is_none(),
        "Preview must remain local"
    );
    f.host.command(Command::GoLive).await.unwrap();
    f.until("physical source decoded over WebRTC", 20, |s| {
        s.viewer.output.borrow().is_some()
    })
    .await;
    let first = f.viewer.output.borrow().as_ref().unwrap().decoded_number;
    f.until("fresh decoded frames before physical action", 10, |s| {
        s.viewer
            .output
            .borrow()
            .as_ref()
            .is_some_and(|i| i.decoded_number > first)
    })
    .await;
    if case == "paused-revocation" {
        f.host.command(Command::Pause).await.unwrap();
        f.until("paused viewer cleared before revocation", 5, |s| {
            s.viewer.output.borrow().is_none()
        })
        .await;
    }
    record(
        &events,
        serde_json::json!({"event":"action-ready","case":case,"state":snapshot(&f)}),
    );
    // Keep polling production guards while the user operates GNOME. The external
    // harness writes action-complete only after the user confirms the real action.
    let deadline = Instant::now() + Duration::from_secs(360);
    let mut last = Instant::now();
    let mut max_wall_gap_ms = 0;
    let mut armed = false;
    while !completed.exists() {
        max_wall_gap_ms =
            max_wall_gap_ms.max((chrono::Utc::now() - f.host.last_poll_wall).num_milliseconds());
        f.host.poll().await.unwrap();
        f.viewer.poll().await.unwrap();
        if !armed && requested.exists() {
            assert!(
                f.host.capture.is_some(),
                "Capture ended before the physical action was armed"
            );
            assert_eq!(
                f.host.state.host.as_ref().unwrap().state,
                if case == "paused-revocation" {
                    MediaState::Paused
                } else {
                    MediaState::Sharing
                }
            );
            armed = true;
            record(
                &events,
                serde_json::json!({"event":"action-armed","state":snapshot(&f)}),
            );
        }
        if last.elapsed() > Duration::from_secs(1) {
            record(
                &events,
                serde_json::json!({"event":"observation","state":snapshot(&f),"max_wall_gap_ms":max_wall_gap_ms}),
            );
            last = Instant::now();
        }
        assert!(
            Instant::now() < deadline,
            "Physical action was not completed in time"
        );
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
    assert!(
        armed,
        "Arm the actual physical action before acknowledging its completion"
    );
    f.until(
        "physical action releases capture and clears all images",
        15,
        |s| {
            s.host.capture.is_none()
                && s.host.capture_task.is_none()
                && !s.host.state.preview
                && s.host.encoded_rx.borrow().is_none()
                && s.host.output.borrow().is_none()
                && s.viewer.output.borrow().is_none()
        },
    )
    .await;
    let stopped_notice = f.host.state.notice.clone();
    let stopped = snapshot(&f);
    f.pump(8).await;
    assert!(f.host.capture.is_none() && f.host.capture_task.is_none());
    assert!(f.host.output.borrow().is_none() && f.viewer.output.borrow().is_none());
    assert!(
        f.host
            .state
            .host
            .as_ref()
            .is_none_or(|h| h.state == MediaState::Lobby)
    );
    if case == "lock" {
        assert_eq!(
            lancast_media::screen_locked().await,
            Some(false),
            "User must unlock before acknowledging"
        );
    }
    if case == "suspend" {
        assert!(
            max_wall_gap_ms > 3000,
            "Actual suspend must interrupt polling for over three seconds"
        );
    }
    record(
        &events,
        serde_json::json!({"event":"passed","case":case,"stopped_state":stopped,"stopped_notice":stopped_notice,"max_wall_gap_ms":max_wall_gap_ms,"no_automatic_resume_seconds":8,"final_state":snapshot(&f)}),
    );
    f.close().await;
}

/// Real display changes are performed by the explicitly opted-in companion
/// controller. This test polls the production Engine throughout those changes.
#[tokio::test]
#[ignore = "interactive GNOME scale/hotplug; explicit opt-in and display controller required"]
async fn portal_scale_and_monitor_hotplug() {
    assert_eq!(std::env::var("LANCAST_PHYSICAL_TEST").as_deref(), Ok("1"));
    assert!(lancast_media::uses_portal());
    let out = PathBuf::from(std::env::var_os("LANCAST_PHYSICAL_OUTPUT").unwrap())
        .canonicalize()
        .unwrap();
    let project = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    assert!(out.starts_with(project.join(".build/gui-walkthrough")));
    let events = out.join("display-events.jsonl");
    assert!(!events.exists(), "Fresh output required");
    let mut f = Fixture::new().await;
    f.pair().await;
    f.request("Ubuntu viewer").await;
    f.admit("Ubuntu viewer").await;
    record(&events, serde_json::json!({"event":"choose-window"}));
    f.host
        .command(Command::Preview(Source::Window(0), true))
        .await
        .unwrap();
    f.until("physical display preview", 180, |s| s.host.state.preview)
        .await;
    f.host.command(Command::GoLive).await.unwrap();
    f.until("display test decoded video", 20, |s| {
        s.viewer.output.borrow().is_some()
    })
    .await;
    let state: serde_json::Value =
        serde_json::from_slice(&std::fs::read(out.join("source-state.json")).unwrap()).unwrap();
    let first = f.viewer.output.borrow().clone().unwrap();
    let generated = display_observer::analyze(&first, &state);
    record(
        &events,
        serde_json::json!({"event":"window-identity","generated":generated,"size":[first.width,first.height]}),
    );
    assert!(
        generated["blue"].as_u64().unwrap_or(0) >= 500,
        "Select the owned generated source"
    );
    std::fs::write(out.join("source-command.tmp"), b"{\"action\":\"restore\"}").unwrap();
    std::fs::rename(
        out.join("source-command.tmp"),
        out.join("source-command.json"),
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(90);
    let mut stable: Option<([i64; 2], Instant)> = None;
    let mut cursor_samples = vec![];
    let mut last_frame = None;
    let mut pointer_observations = vec![];
    let mut observation_time = Instant::now() - Duration::from_secs(1);
    // Wait for a stationary pointer, rather than sampling immediately after it
    // enters the target while the user is still moving it.
    while Instant::now() < deadline && cursor_samples.len() < 6 {
        f.host.poll().await.unwrap();
        f.viewer.poll().await.unwrap();
        let state: serde_json::Value =
            serde_json::from_slice(&std::fs::read(out.join("source-state.json")).unwrap()).unwrap();
        let point = [
            state["pointer"][0].as_i64().unwrap(),
            state["pointer"][1].as_i64().unwrap(),
        ];
        let target = state["inside"] == true
            && (510..590).contains(&point[0])
            && (95..118).contains(&point[1]);
        if observation_time.elapsed() > Duration::from_millis(250) {
            if let Some(frame) = f.viewer.output.borrow().clone() {
                pointer_observations.push(serde_json::json!({"point":point,"inside":state["inside"],"target":target,"age_ms":frame.received.elapsed().as_millis(),"frame":frame.decoded_number,"generated":display_observer::analyze(&frame,&state)}));
            }
            observation_time = Instant::now();
        }
        if !target {
            stable = None;
            cursor_samples.clear();
        } else if stable
            .is_none_or(|(p, _)| (p[0] - point[0]).abs() > 2 || (p[1] - point[1]).abs() > 2)
        {
            stable = Some((point, Instant::now()));
            cursor_samples.clear();
        } else if stable.is_some_and(|(_, since)| since.elapsed() > Duration::from_secs(2))
            && let Some(frame) = f.viewer.output.borrow().clone()
            && frame.received.elapsed() < Duration::from_millis(250)
            && last_frame != Some(frame.decoded_number)
        {
            let value = display_observer::analyze(&frame, &state);
            let patch = &value["cursor_patch"];
            if patch["white"].as_u64().unwrap_or(0) + patch["black"].as_u64().unwrap_or(0) >= 20 {
                cursor_samples.push(serde_json::json!({"frame":frame.decoded_number,"size":[frame.width,frame.height],"generated":value,"pointer":point}));
            }
            last_frame = Some(frame.decoded_number);
        }
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
    record(
        &events,
        serde_json::json!({"event":"stationary-pointer","passed":cursor_samples.len()>=6,"samples":cursor_samples,"observations":pointer_observations}),
    );
    std::fs::write(out.join("scale.ready"), b"ready").unwrap();
    let deadline = Instant::now() + Duration::from_secs(70);
    let mut scale_samples = vec![];
    let mut last = Instant::now() - Duration::from_secs(1);
    while !out.join("scale-restored.json").exists() {
        f.host.poll().await.unwrap();
        f.viewer.poll().await.unwrap();
        if last.elapsed() > Duration::from_millis(250) {
            let image = f.viewer.output.borrow().clone();
            scale_samples.push(serde_json::json!({"scale_applied":out.join("scale-applied.json").exists(),"state":snapshot(&f),"image":image.as_ref().map(|i|serde_json::json!({"size":[i.width,i.height],"age_ms":i.received.elapsed().as_millis(),"frame":i.decoded_number}))}));
            last = Instant::now();
        }
        assert!(
            Instant::now() < deadline,
            "Display controller did not restore the scale"
        );
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
    f.pump(3).await;
    let continued = f.host.capture.is_some() && f.viewer.output.borrow().is_some();
    let stopped = f.host.capture.is_none()
        && f.host.output.borrow().is_none()
        && f.viewer.output.borrow().is_none();
    assert!(
        continued || stopped,
        "Display change left inconsistent images/capture"
    );
    record(
        &events,
        serde_json::json!({"event":"scale-result","continued":continued,"stopped_cleanly":stopped,"samples":scale_samples,"state":snapshot(&f)}),
    );
    f.host.command(Command::StopSharing).await.unwrap();
    f.until("window stop clears image", 8, |s| {
        s.viewer.output.borrow().is_none()
    })
    .await;
    record(&events, serde_json::json!({"event":"choose-monitor"}));
    f.host
        .command(Command::Preview(Source::Desktop, true))
        .await
        .unwrap();
    f.until("external monitor preview", 180, |s| s.host.state.preview)
        .await;
    f.host.command(Command::GoLive).await.unwrap();
    f.until("external monitor decoded video", 20, |s| {
        s.viewer.output.borrow().is_some()
    })
    .await;
    let first = f.viewer.output.borrow().as_ref().unwrap().decoded_number;
    f.until("external monitor fresh video", 10, |s| {
        s.viewer
            .output
            .borrow()
            .as_ref()
            .is_some_and(|i| i.decoded_number > first)
    })
    .await;
    std::fs::write(out.join("hotplug.ready"), b"ready").unwrap();
    record(
        &events,
        serde_json::json!({"event":"hotplug-ready","state":snapshot(&f)}),
    );
    let deadline = Instant::now() + Duration::from_secs(360);
    while !out.join("hotplug-disconnected.json").exists() {
        f.pump(1).await;
        assert!(Instant::now() < deadline, "Monitor was not unplugged");
    }
    f.until("unplug releases capture and clears both images", 15, |s| {
        s.host.capture.is_none()
            && s.host.capture_task.is_none()
            && s.host.encoded_rx.borrow().is_none()
            && s.host.output.borrow().is_none()
            && s.viewer.output.borrow().is_none()
    })
    .await;
    record(
        &events,
        serde_json::json!({"event":"hotplug-stopped","state":snapshot(&f)}),
    );
    while !out.join("hotplug-restored.json").exists() {
        f.pump(1).await;
        assert!(
            Instant::now() < deadline,
            "Monitor was not reconnected/restored"
        );
    }
    f.pump(8).await;
    assert!(f.host.capture.is_none() && f.host.capture_task.is_none());
    assert!(f.host.output.borrow().is_none() && f.viewer.output.borrow().is_none());
    record(
        &events,
        serde_json::json!({"event":"display-passed","no_automatic_resume_seconds":8,"state":snapshot(&f),"saved_images_or_video":false}),
    );
    f.close().await;
}
