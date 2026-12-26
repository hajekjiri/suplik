//! Dev server: the same UI and core in an ordinary browser. Listens on 127.0.0.1 only.
//! With ffmpeg in PATH, SUPLIK_HEVC=1 shows what Windows does with HEVC: nothing plays directly, videos are converted.
//! SUPLIK_DATA=/path [SUPLIK_PORT=4173] cargo run --example dev_server -- /dir/with/photos
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use suplik::{api, hevc, streets::Streets, thumbs, video};
use tiny_http::{Header, Response, Server};

fn main() {
    let pick = std::env::args().nth(1).expect("usage: dev_server DIR");
    let data = PathBuf::from(std::env::var("SUPLIK_DATA").expect("set SUPLIK_DATA"));
    let ui = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../ui"));
    let lib = suplik::open(&data, &std::env::var("HOME").unwrap_or_default()).unwrap();
    lib.start();
    let pool = thumbs::Pool::start();
    thumbs::prepare(lib.clone(), data.join("thumbs"));
    // SUPLIK_STREETS=http://127.0.0.1:… replaces the real map source.
    let streets = Arc::new(match std::env::var("SUPLIK_STREETS") { Ok(s) => Streets::with(data.join("streets"), &s, 200 << 20), Err(_) => Streets::new(data.join("streets")) });
    let hevc = Arc::new(hevc::Sessions::new(std::env::var_os("SUPLIK_HEVC").map(|_| ffmpeg::encoder as hevc::MakeEncoder)));
    let server = Server::http(format!("127.0.0.1:{}", std::env::var("SUPLIK_PORT").unwrap_or("4173".into()))).unwrap();
    for mut req in server.incoming_requests() {
        if req.url() == "/call/tile" {
            let streets = streets.clone();
            std::thread::spawn(move || {
                let args: Value = serde_json::from_reader(req.as_reader()).unwrap_or_default();
                let r = serde_json::from_value(args["at"].clone()).map_err(|e| e.to_string()).and_then(|t| streets.tile(t));
                let (status, body) = match r { Ok(b) => (200, b), Err(e) => (500, e.into_bytes()) };
                let _ = req.respond(Response::from_data(body).with_status_code(status));
            });
            continue;
        }
        if req.url() == "/call/hevc_next" {
            let hevc = hevc.clone();
            std::thread::spawn(move || {
                let args: Value = serde_json::from_reader(req.as_reader()).unwrap_or_default();
                let (status, body) = match hevc.next(args["session"].as_u64().unwrap_or(0)) { Ok(b) => (200, b), Err(e) => (500, e.into_bytes()) };
                let _ = req.respond(Response::from_data(body).with_status_code(status));
            });
            continue;
        }
        let (streets, hevc) = (streets.clone(), hevc.clone());
        let (lib, dir, ui, pick) = (lib.clone(), data.join("thumbs"), ui.clone(), pick.clone());
        pool.push(move |late| {
            let url = req.url().split('?').next().unwrap().to_string();
            if let Some(p) = url.strip_prefix("/foto").filter(|p| p.starts_with("/play/")) {
                if std::env::var_os("SUPLIK_HEVC").is_some() { let _ = req.respond(Response::empty(404)); return }
                let range = req.headers().iter().find(|h| h.field.equiv("range")).map(|h| h.value.to_string());
                let p = video::play(&lib, p, range.as_deref());
                let mut r = Response::from_data(p.body).with_status_code(p.status).with_chunked_threshold(usize::MAX);
                for (k, v) in [("content-type", Some(p.mime.to_string())), ("accept-ranges", Some("bytes".into())), ("content-range", p.range)] { if let Some(v) = v { r.add_header(Header::from_bytes(k, v).unwrap()) } }
                let _ = req.respond(r);
                return;
            }
            let (status, mime, body) = if let Some(p) = url.strip_prefix("/foto") {
                let a = thumbs::answer(&lib, &dir, p, late);
                (a.status, a.mime, a.body)
            } else if let Some(cmd) = url.strip_prefix("/call/") {
                let args: Value = serde_json::from_reader(req.as_reader()).unwrap_or(json!({}));
                let r = match cmd {
                    // Even the “whole computer” button stays inside the given folder during development.
                    "pick_folder" | "whole" => api::call(&lib, "add_folder", json!({ "path": pick })).map(|_| json!(true)),
                    "streets" => { streets.want(serde_json::from_value(args["tiles"].clone()).unwrap_or_default()); Ok(Value::Null) }
                    "hevc_open" => hevc.open_id(&lib, &args),
                    "hevc_close" => { hevc.close(args["session"].as_u64().unwrap_or(0)); Ok(Value::Null) }
                    "map_source" | "reveal" | "open_video" | "download_page" | "update_install" => Ok(Value::Null),
                    _ => api::call(&lib, cmd, args),
                };
                match r { Ok(v) => (200, "application/json", v.to_string().into_bytes()), Err(e) => (500, "text/plain", e.into_bytes()) }
            } else {
                let name = if url == "/" { "index.html" } else { url.trim_start_matches('/') };
                let mime = match name.rsplit('.').next() { Some("js") => "text/javascript", Some("css") => "text/css", Some("svg") => "image/svg+xml", _ => "text/html; charset=utf-8" };
                match std::fs::read(ui.join(name.replace("..", ""))) { Ok(b) => (200, mime, b), Err(_) => (404, "text/plain", vec![]) }
            };
            let _ = req.respond(Response::from_data(body).with_status_code(status).with_header(Header::from_bytes("content-type", mime).unwrap()));
        });
    }
}

/// Stands in for the H.264 encoder of Windows.
#[path = "../tests/ffmpeg/mod.rs"]
mod ffmpeg;
