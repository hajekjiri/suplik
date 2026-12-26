//! Dev server: the same UI and core in an ordinary browser. Listens on 127.0.0.1 only.
//! SUPLIK_DATA=/path [SUPLIK_PORT=4173] cargo run --example dev_server -- /dir/with/photos
use serde_json::{Value, json};
use std::path::PathBuf;
use suplik::{api, thumbs};
use tiny_http::{Header, Response, Server};

fn main() {
    let pick = std::env::args().nth(1).expect("usage: dev_server DIR");
    let data = PathBuf::from(std::env::var("SUPLIK_DATA").expect("set SUPLIK_DATA"));
    let ui = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../ui"));
    let lib = suplik::open(&data, &std::env::var("HOME").unwrap_or_default()).unwrap();
    lib.start();
    let pool = thumbs::Pool::start();
    thumbs::prepare(lib.clone(), data.join("thumbs"));
    let server = Server::http(format!("127.0.0.1:{}", std::env::var("SUPLIK_PORT").unwrap_or("4173".into()))).unwrap();
    for mut req in server.incoming_requests() {
        let (lib, dir, ui, pick) = (lib.clone(), data.join("thumbs"), ui.clone(), pick.clone());
        pool.push(move |late| {
            let url = req.url().split('?').next().unwrap().to_string();
            let (status, mime, body) = if let Some(p) = url.strip_prefix("/foto") {
                let a = thumbs::answer(&lib, &dir, p, late);
                (a.status, a.mime, a.body)
            } else if let Some(cmd) = url.strip_prefix("/call/") {
                let args: Value = serde_json::from_reader(req.as_reader()).unwrap_or(json!({}));
                let r = match cmd {
                    // Even the “whole computer” button stays inside the given folder during development.
                    "pick_folder" | "whole" => api::call(&lib, "add_folder", json!({ "path": pick })).map(|_| json!(true)),
                    "reveal" | "download_page" | "update_install" => Ok(Value::Null),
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
