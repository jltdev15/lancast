//! Opt-in receiver for an installed-GUI physical capture test. Saves metadata only.
use anyhow::{Context, Result};
use lancast_core::MediaState;
use lancast_media::{Decoder, RgbaFrame};
use lancast_network::{
    adapters,
    client::{ClientHandle, JoinDetails},
};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::watch;
#[tokio::main]
async fn main() -> Result<()> {
    let out = PathBuf::from(std::env::args_os().nth(1).context("explicit test output")?)
        .canonicalize()?;
    let project = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()?;
    assert!(out.starts_with(project.join(".build/gui-walkthrough")));
    let info: serde_json::Value =
        serde_json::from_slice(&std::fs::read(out.join("observer-info.json"))?)?;
    let scope = adapters()?
        .into_iter()
        .find(|s| s.address.to_string() == info["address"].as_str().unwrap())
        .context("fixture LAN")?;
    let client = ClientHandle::start(
        scope,
        info["endpoint"].as_str().unwrap().parse()?,
        info["fingerprint"].as_str().unwrap().into(),
        JoinDetails {
            name: "Physical metadata observer".into(),
            computer: "Ubuntu test receiver".into(),
            os: "Linux".into(),
            code: None,
        },
    );
    let mut encoded = client.frames.clone();
    let mut state = client.status.clone();
    let (output, mut decoded) = watch::channel::<Option<Arc<RgbaFrame>>>(None);
    let mut decoder: Option<Decoder> = None;
    let mut format = None;
    let mut count = 0u64;
    let mut tick = tokio::time::interval(Duration::from_millis(200));
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(1800) && !out.join("observer-stop").exists() {
        tokio::select! {
         r=encoded.changed()=>{r?;let frame=encoded.borrow_and_update().clone();if let Some(f)=frame {let next=(f.generation,f.width,f.height);if format!=Some(next){if let Some(d)=&mut decoder{d.clear()?;}decoder=Some(Decoder::new(output.clone())?);format=Some(next);}decoder.as_mut().unwrap().push(&f)?;}else{if let Some(d)=&mut decoder{d.clear()?;}output.send_replace(None);}},
         r=decoded.changed()=>{r?;if decoded.borrow_and_update().is_some(){count+=1;}},
         r=state.changed()=>{r?;let s=state.borrow_and_update();if s.state!=MediaState::Sharing||!s.admitted{if let Some(d)=&mut decoder{d.clear()?;}output.send_replace(None);}},
         _=tick.tick()=>{
          let source:serde_json::Value=std::fs::read(out.join("source-state.json")).ok().and_then(|b|serde_json::from_slice(&b).ok()).unwrap_or_default();
          let monitor=std::fs::read_to_string(out.join("mode")).unwrap_or_default().trim()=="monitor";
          let frame=output.borrow().clone();let status=state.borrow().clone();
          let mut v=serde_json::json!({"utc":chrono::Utc::now().to_rfc3339(),"frames":count,"image":false,"state":format!("{:?}",status.state),"admitted":status.admitted,"error":status.last_error,"monitor":monitor});
          if let Some(f)=frame.filter(|f|f.received.elapsed()<Duration::from_secs(2)) {v["image"]=true.into();v["format"]=serde_json::json!([f.width,f.height]);v["age_ms"]=(f.received.elapsed().as_millis()as u64).into();if !monitor{v["generated_content"]=analyze(&f,&source);}}
          let temporary=out.join("observation.tmp");std::fs::write(&temporary,serde_json::to_vec(&v)?)?;std::fs::rename(temporary,out.join("observation.json"))?;
         }
        }
    }
    client.leave().await;
    Ok(())
}
pub(crate) fn analyze(f: &RgbaFrame, source: &serde_json::Value) -> serde_json::Value {
    let target = source["marker_rgb"]
        .as_array()
        .map(|a| {
            [
                a[0].as_i64().unwrap() as i32,
                a[1].as_i64().unwrap() as i32,
                a[2].as_i64().unwrap() as i32,
            ]
        })
        .unwrap_or([20, 34, 53]);
    let mut marker_pixels = 0u64;
    let mut blue = 0u64;
    let mut blue_x = 0u64;
    let mut minx = f.width;
    let mut miny = f.height;
    let mut maxx = 0;
    let mut maxy = 0;
    for (i, p) in f.pixels.as_chunks::<4>().0.iter().enumerate() {
        let x = i as u32 % f.width;
        let y = i as u32 / f.width;
        // VP8 and range conversion can move saturated colors by several
        // levels. The unique magenta border is combined with the blue source
        // marker; allow compression variation rather than rejecting it.
        if (p[0] as i32 - target[0]).abs() < 40
            && (p[1] as i32 - target[1]).abs() < 40
            && (p[2] as i32 - target[2]).abs() < 40
        {
            marker_pixels += 1;
            minx = minx.min(x);
            miny = miny.min(y);
            maxx = maxx.max(x);
            maxy = maxy.max(y);
        }
        if p[0] > 60 && p[0] < 110 && p[1] > 125 && p[1] < 180 && p[2] > 205 {
            blue += 1;
            blue_x += x as u64;
        }
    }
    let mut result = serde_json::json!({"blue":blue,"blue_x":if blue>0{blue_x as f64/blue as f64}else{0.0},"dark_bbox":[minx,miny,maxx,maxy],"marker_pixels":marker_pixels});
    if source["inside"].as_bool() == Some(true) && maxx > minx && maxy > miny {
        let px = source["pointer"][0].as_f64().unwrap_or(-100.0);
        let py = source["pointer"][1].as_f64().unwrap_or(-100.0);
        let sw = source["size"][0].as_f64().unwrap_or(640.0);
        let sh = source["size"][1].as_f64().unwrap_or(360.0);
        let x = minx as i32 + (px * (maxx - minx + 1) as f64 / sw) as i32;
        let y = miny as i32 + (py * (maxy - miny + 1) as f64 / sh) as i32;
        let mut white = 0;
        let mut black = 0;
        for dy in -20..=20 {
            for dx in -20..=20 {
                let (xx, yy) = (x + dx, y + dy);
                if xx >= 0 && yy >= 0 && xx < f.width as i32 && yy < f.height as i32 {
                    let i = (yy as usize * f.width as usize + xx as usize) * 4;
                    let p = &f.pixels[i..i + 3];
                    if p.iter().all(|&v| v > 210) {
                        white += 1;
                    }
                    if p.iter().all(|&v| v < 9) {
                        black += 1;
                    }
                }
            }
        }
        result["cursor_patch"] =
            serde_json::json!({"white":white,"black":black,"point":[x,y],"source_pointer":[px,py]});
    }
    result
}

#[cfg(test)]
mod calibration_tests {
    use super::*;
    fn fixture(cursor: bool) -> RgbaFrame {
        let mut pixels = [20, 34, 53, 255].repeat(1280 * 720);
        for y in 200..380 {
            for x in 300..620 {
                if !(310..610).contains(&x) || !(210..370).contains(&y) {
                    pixels[(y * 1280 + x) * 4..(y * 1280 + x) * 4 + 4]
                        .copy_from_slice(&[255, 0, 255, 255]);
                }
            }
        }
        if cursor {
            for y in 246..255 {
                for x in 566..575 {
                    pixels[(y * 1280 + x) * 4..(y * 1280 + x) * 4 + 4]
                        .copy_from_slice(&[255, 255, 255, 255]);
                }
            }
        }
        RgbaFrame {
            width: 1280,
            height: 720,
            pixels: Arc::from(pixels),
            received: Instant::now(),
            decoded_number: 1,
        }
    }
    #[test]
    fn unique_border_locates_cursor_despite_same_color_elsewhere() {
        let source = serde_json::json!({"size":[640,360],"pointer":[540,100],"inside":true,"marker_rgb":[255,0,255]});
        let f = fixture(true);
        let v = analyze(&f, &source);
        assert_eq!(v["dark_bbox"], serde_json::json!([300, 200, 619, 379]));
        assert!(v["cursor_patch"]["white"].as_u64().unwrap() >= 81);
        let old = analyze(
            &f,
            &serde_json::json!({"size":[640,360],"pointer":[540,100],"inside":true}),
        );
        assert_eq!(old["cursor_patch"]["white"], 0);
    }
    #[test]
    fn hidden_cursor_does_not_inherit_marker_pixels() {
        let source = serde_json::json!({"size":[640,360],"pointer":[540,100],"inside":true,"marker_rgb":[255,0,255]});
        let v = analyze(&fixture(false), &source);
        assert_eq!(v["cursor_patch"]["white"], 0);
        assert_eq!(v["cursor_patch"]["black"], 0);
    }
}
