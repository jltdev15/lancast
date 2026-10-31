//! Opt-in physical tests. The user operates GNOME; this code never locks/sleeps
//! the computer, changes permissions, or injects synthetic desktop state.
use super::*;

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
