#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use serde_json::{Value, json};
use std::sync::Arc;
use suplik::{api, hevc, library::Library, streets::{Streets, Tile}, thumbs, update, video};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

struct App { lib: Arc<Library>, pool: Arc<thumbs::Pool>, thumbs: std::path::PathBuf, streets: Arc<Streets>, hevc: Arc<hevc::Sessions> }

#[tauri::command(async)]
fn call(app: AppHandle, state: State<'_, App>, cmd: String, args: Value) -> Result<Value, String> {
    match &*cmd {
        "pick_folder" => {
            let Some(p) = app.dialog().file().set_title("Vyberte složku s fotkami nebo videi").blocking_pick_folder() else { return Ok(json!(false)) };
            let path = p.into_path().map_err(|e| e.to_string())?;
            api::call(&state.lib, "add_folder", json!({ "path": path }))?;
            Ok(json!(true))
        }
        "reveal" => {
            let id = args["id"].as_i64().unwrap_or(-1);
            let f = state.lib.db().file(id).ok_or("The photo is gone.")?;
            tauri_plugin_opener::reveal_item_in_dir(&f.path).map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        // Only a video the library knows: nothing else, least of all a program, can be started this way.
        "open_video" => {
            let id = args["id"].as_i64().unwrap_or(-1);
            let f = state.lib.db().file(id).filter(|f| state.lib.rules.is_video(&f.path)).ok_or("The video is gone.")?;
            #[cfg(target_os = "linux")]
            suplik::linux::open(&f.path).map_err(|e| e.to_string())?;
            #[cfg(not(target_os = "linux"))]
            tauri_plugin_opener::open_path(&f.path, None::<&str>).map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "hevc_open" => state.hevc.open_id(&state.lib, &args),
        "hevc_close" => { state.hevc.close(args["session"].as_u64().unwrap_or(0)); Ok(Value::Null) }
        #[cfg(target_os = "linux")]
        "video_address" => suplik::linux::address(&state.lib, args["id"].as_i64().unwrap_or(-1)).map(Value::from).ok_or("The video is gone.".into()),
        "update_install" => {
            let program = update::install(None)?;
            update::relaunch(&program).map_err(|e| e.to_string())?;
            app.exit(0);
            Ok(Value::Null)
        }
        "map_source" => {
            tauri_plugin_opener::open_url(suplik::streets::credit(args["id"].as_i64()), None::<&str>).map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "streets" => { state.streets.want(serde_json::from_value(args["tiles"].clone()).map_err(|e| e.to_string())?); Ok(Value::Null) }
        "download_page" => {
            tauri_plugin_opener::open_url(update::PAGE, None::<&str>).map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        _ => api::call(&state.lib, &cmd, args),
    }
}

/// One tile of the close-up map as bytes. Waiting for the network has its own threads, so it holds up nothing else.
#[tauri::command]
async fn tile(state: State<'_, App>, at: Tile) -> Result<tauri::ipc::Response, String> {
    let streets = state.streets.clone();
    tauri::async_runtime::spawn_blocking(move || streets.tile(at)).await.map_err(|e| e.to_string())?.map(tauri::ipc::Response::new)
}

/// The next piece of a converted video. Waits for the decoder, so it has its own thread.
#[tauri::command]
async fn hevc_next(state: State<'_, App>, session: u64) -> Result<tauri::ipc::Response, String> {
    let hevc = state.hevc.clone();
    tauri::async_runtime::spawn_blocking(move || hevc.next(session)).await.map_err(|e| e.to_string())?.map(tauri::ipc::Response::new)
}

fn main() {
    #[cfg(target_os = "linux")]
    suplik::linux::prepare();
    update::wait_for_old();
    // Update without a window: “--update” takes the latest stable release, “--update 1.2.0” exactly that one.
    let mut args = std::env::args().skip_while(|a| a != "--update");
    if args.next().is_some() {
        let done = update::install(args.next().as_deref()).and_then(|p| update::relaunch(&p).map_err(|e| e.to_string()));
        if let Err(e) = &done { eprintln!("{e}") }
        std::process::exit(done.is_err().into());
    }
    // “--check-video FILE [OUTPUT.txt]” writes how the conversion of an HEVC video goes on this computer, and ends.
    let mut args = std::env::args_os().skip_while(|a| a != "--check-video").skip(1);
    if let Some(video) = args.next() {
        let to = args.next().unwrap_or("Suplik-video.txt".into());
        let done = std::fs::write(to, hevc::check(video.as_ref(), hevc::system_encoder()));
        std::process::exit(done.is_err().into());
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(w) = app.get_webview_window("main") { let _ = w.unminimize(); let _ = w.set_focus(); }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .register_asynchronous_uri_scheme_protocol("foto", |ctx, req, respond| {
            let (app, path) = (ctx.app_handle().clone(), req.uri().path().to_string());
            let Some(state) = app.try_state::<App>() else { return };
            // Playing must not wait behind thumbnails, and the pool may drop old requests.
            if path.starts_with("/play/") {
                let (lib, range) = (state.lib.clone(), req.headers().get("range").and_then(|r| r.to_str().ok()).map(str::to_string));
                std::thread::spawn(move || {
                    let p = video::play(&lib, &path, range.as_deref());
                    let mut r = tauri::http::Response::builder().status(p.status).header("content-type", p.mime).header("accept-ranges", "bytes").header("cache-control", "no-store");
                    if let Some(range) = &p.range { r = r.header("content-range", range) }
                    respond.respond(r.body(p.body).unwrap());
                });
                return;
            }
            state.pool.push({
                let app = app.clone();
                move |late| {
                    let s = app.state::<App>();
                    let a = thumbs::answer(&s.lib, &s.thumbs, &path, late);
                    let cache = if a.status == 200 { "max-age=31536000, immutable" } else { "no-store" };
                    respond.respond(tauri::http::Response::builder().status(a.status).header("content-type", a.mime).header("cache-control", cache).body(a.body).unwrap());
                }
            });
        })
        .setup(|app| {
            // On a small screen the default window would reach under the taskbar.
            if let Some(w) = app.get_webview_window("main") && let Ok(Some(m)) = w.current_monitor() {
                let (area, size) = (m.work_area().size, w.outer_size()?);
                if size.width > area.width || size.height > area.height { w.maximize()?; }
            }
            let data = match std::env::var_os("SUPLIK_DATA") { Some(d) => d.into(), None => app.path().app_local_data_dir()? };
            let home = app.path().home_dir()?.to_string_lossy().to_string();
            let lib = suplik::open(&data, &home)?;
            lib.start();
            // Once the new version has kept running, the previous one is no longer needed.
            std::thread::spawn(|| { std::thread::sleep(std::time::Duration::from_secs(10)); update::clean() });
            thumbs::prepare(lib.clone(), data.join("thumbs"));
            app.manage(App { lib, pool: thumbs::Pool::start(), thumbs: data.join("thumbs"), streets: Arc::new(Streets::new(data.join("streets"))), hevc: Arc::new(hevc::Sessions::new(hevc::system_encoder())) });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![call, tile, hevc_next])
        .run(tauri::generate_context!())
        .expect("failed to start Šuplík");
}
