mod radial;

use crate::{
    catalog::{self, Engines, Mode, Operation},
    engine::{self, Cancel, Engine, Options, Outcome},
    files,
    preferences::Preferences,
    windows_native::{self, Gesture},
};
use anyhow::{anyhow, bail, Result};
use base64::Engine as _;
use serde::Serialize;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
};
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, DragDropEvent, Emitter, Manager, RunEvent, State, WebviewWindow, WindowEvent,
};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use tauri_plugin_notification::NotificationExt;

#[derive(Clone, Serialize)]
struct Activity {
    title: String,
    detail: String,
    path: Option<PathBuf>,
    ok: bool,
}

#[derive(Clone, Serialize)]
struct Pending {
    token: u64,
    files: Vec<PathBuf>,
    operation: Operation,
}

#[derive(Clone, Serialize)]
struct View {
    preferences: Preferences,
    engines: Engines,
    history: Vec<Activity>,
    shelf: Vec<PathBuf>,
    busy: bool,
    cancellable: bool,
    status: String,
    pending: Option<Pending>,
}

struct Data {
    engine: Engine,
    history: Vec<Activity>,
    shelf: Vec<PathBuf>,
    status: String,
    pending: Option<Pending>,
    job: Option<Job>,
    quitting: bool,
}

struct Job {
    cancel: Option<Cancel>,
    label: String,
}

struct Desktop {
    home: PathBuf,
    locations: Vec<PathBuf>,
    data: Mutex<Data>,
    wheel: Mutex<Option<radial::OpenWheel>>,
    wheel_updates: Mutex<Option<tauri::ipc::Channel<Option<radial::WheelView>>>>,
    sequence: AtomicU64,
    lab: Mutex<Option<(tempfile::TempDir, PathBuf)>>,
}

impl Desktop {
    fn new() -> Self {
        let home = std::env::var_os("SHIFTDRAG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(Preferences::home);
        let mut locations = Vec::new();
        if let Some(parent) = std::env::current_exe()
            .ok()
            .and_then(|path| path.parent().map(Path::to_path_buf))
        {
            locations.push(parent);
        }
        #[cfg(debug_assertions)]
        locations.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../build"));
        let engine = Engine::new(Preferences::load(&home), &locations);
        let args = std::env::args().collect::<Vec<_>>();
        let initial_files = std::env::current_dir()
            .map(|cwd| from_args(&args, &cwd))
            .unwrap_or_default();
        // WebView2 can begin frontend IPC while Tauri is still opening its windows.
        let wheel = (!initial_files.is_empty())
            .then(|| radial::OpenWheel::new(Mode::Convert, initial_files, false, 1, &engine));
        Self {
            home,
            locations,
            sequence: AtomicU64::new(2),
            wheel: Mutex::new(wheel),
            wheel_updates: Mutex::new(None),
            lab: Mutex::new(None),
            data: Mutex::new(Data {
                engine,
                history: Vec::new(),
                shelf: Vec::new(),
                pending: None,
                job: None,
                quitting: false,
                status: "Ready".into(),
            }),
        }
    }

    fn next(&self) -> u64 {
        self.sequence.fetch_add(1, Ordering::Relaxed)
    }

    fn snapshot(&self) -> View {
        let data = self.data.lock().unwrap();
        View {
            preferences: data.engine.preferences.clone(),
            engines: data.engine.engines.clone(),
            history: data.history.clone(),
            shelf: data.shelf.clone(),
            busy: data.job.is_some(),
            cancellable: data.job.as_ref().is_some_and(|job| job.cancel.is_some()),
            status: data.status.clone(),
            pending: data.pending.clone(),
        }
    }
}

fn view(app: &AppHandle) {
    let _ = app.emit("desktop-state", app.state::<Desktop>().snapshot());
}

fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

pub(super) fn report(app: &AppHandle, detail: String) {
    let state = app.state::<Desktop>();
    log(&state.home, "errors.log", &detail);
    {
        let mut data = state.data.lock().unwrap();
        data.status = detail.clone();
        push(&mut data, "ShiftDrag".into(), detail, None, false);
    }
    view(app);
}

fn log(home: &Path, file: &str, text: &str) {
    if fs::create_dir_all(home).is_ok() {
        if let Ok(mut stream) = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(home.join(file))
        {
            let time = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            let _ = writeln!(stream, "{time} {text}");
        }
    }
}

fn push(data: &mut Data, title: String, detail: String, path: Option<PathBuf>, ok: bool) {
    data.history.insert(
        0,
        Activity {
            title,
            detail,
            path,
            ok,
        },
    );
    data.history.truncate(100);
}

fn human_count(count: usize) -> String {
    if count == 1 {
        "1 file".into()
    } else {
        format!("{count} files")
    }
}

fn completed(app: &AppHandle, operation: &Operation, outcome: Outcome) {
    let state = app.state::<Desktop>();
    let (notify, exit) = {
        let mut data = state.data.lock().unwrap();
        let label = data
            .job
            .take()
            .map_or_else(|| operation.label.clone(), |job| job.label);
        for path in &outcome.outputs {
            push(
                &mut data,
                format!("{} · {}", operation.label, engine::filename(path)),
                path.display().to_string(),
                Some(path.clone()),
                true,
            );
        }
        if outcome.canceled {
            data.status = "Job canceled".into();
            push(
                &mut data,
                label,
                "Canceled. Previously saved outputs are available in Activity.".into(),
                None,
                false,
            );
        } else if let Some(error) = outcome.error {
            log(&state.home, "errors.log", &error);
            data.status = "Could not finish · see Activity".into();
            push(&mut data, label, error, None, false);
        } else {
            data.status = if outcome.outputs.is_empty() {
                "File action completed".into()
            } else {
                format!("Saved {}", human_count(outcome.outputs.len()))
            };
            if outcome.outputs.is_empty() {
                push(&mut data, label, "File action completed".into(), None, true);
            }
        }
        (data.status.clone(), data.quitting)
    };
    view(app);
    if exit {
        app.exit(0);
    } else if app
        .get_webview_window("main")
        .is_some_and(|window| !window.is_visible().unwrap_or(false))
    {
        let _ = app
            .notification()
            .builder()
            .title("ShiftDrag")
            .body(notify)
            .show();
    }
}

fn shelf_add(app: &AppHandle, files: Vec<PathBuf>) {
    let state = app.state::<Desktop>();
    {
        let mut data = state.data.lock().unwrap();
        for path in files {
            if (path.is_file() || path.is_dir())
                && !data.shelf.iter().any(|existing| same_path(existing, &path))
            {
                data.shelf.push(path);
            }
        }
    }
    view(app);
}

fn same_path(a: &Path, b: &Path) -> bool {
    a.as_os_str().to_string_lossy().to_lowercase() == b.as_os_str().to_string_lossy().to_lowercase()
}

fn show_shelf(app: &AppHandle) -> Result<()> {
    let window = app
        .get_webview_window("shelf")
        .ok_or_else(|| anyhow!("The floating shelf is unavailable."))?;
    window.show()?;
    window.set_focus()?;
    Ok(())
}

fn open_browse(app: &AppHandle, quick: Option<String>) {
    if app.state::<Desktop>().data.lock().unwrap().job.is_some() {
        return;
    }
    let mut dialog = app.dialog().file().set_title(if quick.is_some() {
        "Choose images"
    } else {
        "Choose files for ShiftDrag"
    });
    if let Some(window) = app.get_webview_window("main") {
        dialog = dialog.set_parent(&window);
    }
    if quick.is_some() {
        dialog = dialog.add_filter("Images", catalog::IMAGES);
    }
    let handle = app.clone();
    dialog.pick_files(move |picked| {
        let Some(paths) = picked else { return };
        let paths = paths
            .into_iter()
            .filter_map(|path| path.into_path().ok())
            .collect::<Vec<_>>();
        if paths.is_empty() {
            return;
        }
        let app = handle.clone();
        let _ = handle.run_on_main_thread(move || {
            let result = if let Some(id) = quick {
                let engines = app
                    .state::<Desktop>()
                    .data
                    .lock()
                    .unwrap()
                    .engine
                    .engines
                    .clone();
                match catalog::operations(&paths, Mode::Tools, &engines)
                    .into_iter()
                    .find(|operation| operation.id == id)
                {
                    Some(operation) => select(&app, paths, operation),
                    None => Err(anyhow!(
                        "Choose compatible images. A collage requires at least two images."
                    )),
                }
            } else {
                radial::open(&app, Mode::Convert, paths, false, windows_native::cursor())
            };
            if let Err(error) = result {
                report(&app, format!("{error:#}"));
            }
        });
    });
}

fn select(app: &AppHandle, files: Vec<PathBuf>, operation: Operation) -> Result<()> {
    if files.is_empty() {
        bail!("Choose at least one file.");
    }
    let state = app.state::<Desktop>();
    let id = operation.id.as_str();
    let pending = Pending {
        token: state.next(),
        files: files.clone(),
        operation: operation.clone(),
    };
    if matches!(id, "copy" | "path" | "shelf" | "reveal") {
        let window = app
            .get_webview_window("main")
            .ok_or_else(|| anyhow!("The ShiftDrag workspace is unavailable."))?;
        match id {
            "copy" => windows_native::copy_files(&files)?,
            "path" => windows_native::copy_paths(&window, &files)?,
            "shelf" => {
                shelf_add(app, files);
                show_shelf(app)?;
            }
            "reveal" => windows_native::reveal(&files[0])?,
            _ => unreachable!(),
        }
        {
            let mut data = state.data.lock().unwrap();
            if data.job.is_none() {
                data.status = "File action completed".into();
            }
            push(
                &mut data,
                operation.label,
                "File action completed".into(),
                None,
                true,
            );
        }
        view(app);
        return Ok(());
    }
    if matches!(
        id,
        "resize"
            | "crop"
            | "watermark"
            | "background"
            | "trim"
            | "frame"
            | "speed"
            | "cropvideo"
            | "redactvideo"
            | "splitvideo"
            | "channels"
            | "bleep"
            | "organizepdf"
            | "copyto"
            | "moveto"
    ) {
        {
            let mut data = state.data.lock().unwrap();
            if data.job.is_some() {
                bail!("Finish or cancel the current job first.");
            }
            if data.pending.is_some() {
                bail!("Finish or cancel the open options dialog first.");
            }
            data.pending = Some(pending);
        }
        show_main(app);
        view(app);
    } else {
        start_job(app, pending, Options::new(), None)?;
    }
    Ok(())
}

fn start_job(
    app: &AppHandle,
    pending: Pending,
    options: Options,
    folder: Option<PathBuf>,
) -> Result<()> {
    let state = app.state::<Desktop>();
    let transfer = matches!(pending.operation.id.as_str(), "copyto" | "moveto");
    let cancel = Cancel::default();
    let label = format!(
        "{} · {}",
        pending.operation.label,
        if pending.files.len() == 1 {
            engine::filename(&pending.files[0])
        } else {
            human_count(pending.files.len())
        }
    );
    let engine = {
        let mut data = state.data.lock().unwrap();
        if data.job.is_some() {
            bail!("Finish or cancel the current job first.");
        }
        if data
            .pending
            .as_ref()
            .is_some_and(|current| current.token != pending.token)
        {
            bail!("Finish or cancel the open options dialog first.");
        }
        data.pending = None;
        data.status = format!("Processing · {label}");
        data.job = Some(Job {
            cancel: (!transfer).then(|| cancel.clone()),
            label,
        });
        data.engine.clone()
    };
    view(app);
    let _ = app.emit("show-activity", ());
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let operation = pending.operation.clone();
        let worker_app = app.clone();
        let result = tauri::async_runtime::spawn_blocking(move || {
            if let Some(folder) = folder {
                let moved = pending.operation.id == "moveto";
                match files::transfer(&pending.files, &folder, moved) {
                    Ok(outputs) => Outcome {
                        outputs,
                        error: None,
                        canceled: false,
                    },
                    Err(error) => Outcome {
                        outputs: Vec::new(),
                        error: Some(format!("{error:#}")),
                        canceled: false,
                    },
                }
            } else {
                engine.execute(
                    &pending.files,
                    &pending.operation.id,
                    &options,
                    &cancel,
                    |progress| {
                        worker_app.state::<Desktop>().data.lock().unwrap().status =
                            progress.clone();
                        let _ = worker_app.emit("job-progress", progress);
                    },
                )
            }
        })
        .await
        .unwrap_or_else(|error| Outcome {
            outputs: Vec::new(),
            error: Some(error.to_string()),
            canceled: false,
        });
        completed(&app, &operation, result);
    });
    Ok(())
}

fn quit(app: &AppHandle) {
    let busy = app.state::<Desktop>().data.lock().unwrap().job.is_some();
    if !busy {
        app.exit(0);
        return;
    }
    let handle = app.clone();
    app.dialog()
        .message("Finish the active file action or cancel the current conversion and quit?")
        .title("Quit ShiftDrag")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancel)
        .show(move |confirmed| {
            if !confirmed {
                return;
            }
            let state = handle.state::<Desktop>();
            let mut data = state.data.lock().unwrap();
            data.quitting = true;
            if let Some(job) = &data.job {
                if let Some(cancel) = &job.cancel {
                    cancel.cancel();
                }
            } else {
                drop(data);
                handle.exit(0);
            }
        });
}

fn flip_shortcuts(app: &AppHandle) -> Result<()> {
    let state = app.state::<Desktop>();
    {
        let mut data = state.data.lock().unwrap();
        let mut preferences = data.engine.preferences.clone();
        preferences.enabled = !preferences.enabled;
        preferences.save(&state.home)?;
        data.engine.preferences = preferences;
    }
    view(app);
    Ok(())
}

fn as_message(error: anyhow::Error) -> String {
    format!("{error:#}")
}

#[tauri::command]
fn desktop_state(state: State<'_, Desktop>) -> View {
    state.snapshot()
}

#[tauri::command]
fn browse(app: AppHandle, quick: Option<String>) {
    open_browse(&app, quick);
}

#[tauri::command]
fn toggle_shortcuts(app: AppHandle) -> Result<(), String> {
    flip_shortcuts(&app).map_err(as_message)
}

#[tauri::command]
fn save_preferences(app: AppHandle, mut preferences: Preferences) -> Result<(), String> {
    let state = app.state::<Desktop>();
    preferences.validate().map_err(as_message)?;
    {
        let mut data = state.data.lock().unwrap();
        preferences.save(&state.home).map_err(as_message)?;
        data.engine = Engine::new(preferences, &state.locations);
        data.status = "Preferences saved".into();
    }
    let _ = radial::close(&app);
    view(&app);
    Ok(())
}

#[tauri::command]
async fn choose_folder(app: AppHandle) -> Result<Option<PathBuf>, String> {
    let mut dialog = app.dialog().file().set_title("Choose a destination folder");
    if let Some(window) = app.get_webview_window("main") {
        dialog = dialog.set_parent(&window);
    }
    let (send, recv) = std::sync::mpsc::sync_channel(1);
    dialog.pick_folder(move |folder| {
        let _ = send.send(folder.and_then(|path| path.into_path().ok()));
    });
    tauri::async_runtime::spawn_blocking(move || recv.recv())
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn cancel_job(app: AppHandle) {
    let state = app.state::<Desktop>();
    {
        let mut data = state.data.lock().unwrap();
        if let Some(cancel) = data.job.as_ref().and_then(|job| job.cancel.as_ref()) {
            cancel.cancel();
            data.status = "Canceling…".into();
        }
    }
    view(&app);
}

#[tauri::command]
fn discard_pending(app: AppHandle, token: u64) {
    let state = app.state::<Desktop>();
    {
        let mut data = state.data.lock().unwrap();
        if data
            .pending
            .as_ref()
            .is_some_and(|pending| pending.token == token)
        {
            data.pending = None;
        }
    }
    view(&app);
}

#[tauri::command]
fn run_pending(
    app: AppHandle,
    token: u64,
    options: Options,
    folder: Option<PathBuf>,
) -> Result<(), String> {
    let state = app.state::<Desktop>();
    let pending = state
        .data
        .lock()
        .unwrap()
        .pending
        .clone()
        .filter(|pending| pending.token == token)
        .ok_or_else(|| "This operation has expired.".to_owned())?;
    if matches!(pending.operation.id.as_str(), "copyto" | "moveto") != folder.is_some() {
        return Err("Choose a destination folder for this file action.".into());
    }
    start_job(&app, pending, options, folder).map_err(as_message)
}

#[derive(Serialize)]
struct Preview {
    width: u32,
    height: u32,
    data_url: String,
}

#[tauri::command]
async fn crop_preview(app: AppHandle, token: u64) -> Result<Preview, String> {
    let (engine, path) = {
        let state = app.state::<Desktop>();
        let data = state.data.lock().unwrap();
        let pending = data
            .pending
            .as_ref()
            .filter(|pending| pending.token == token && pending.operation.id == "crop")
            .ok_or_else(|| "The crop has expired.".to_owned())?;
        (data.engine.clone(), pending.files[0].clone())
    };
    tauri::async_runtime::spawn_blocking(move || {
        let (width, height, bytes) = engine
            .image_preview(&path, &Cancel::default())
            .map_err(as_message)?;
        let data_url = format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(bytes)
        );
        Ok(Preview {
            width,
            height,
            data_url,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn open_shelf(app: AppHandle) -> Result<(), String> {
    show_shelf(&app).map_err(as_message)
}

#[tauri::command]
fn remove_shelf(app: AppHandle, path: PathBuf) {
    app.state::<Desktop>()
        .data
        .lock()
        .unwrap()
        .shelf
        .retain(|file| !same_path(file, &path));
    view(&app);
}

#[tauri::command]
fn reveal_output(app: AppHandle, path: PathBuf) -> Result<(), String> {
    let state = app.state::<Desktop>();
    let data = state.data.lock().unwrap();
    if !data
        .history
        .iter()
        .any(|item| item.path.as_ref() == Some(&path))
    {
        return Err("The output is no longer in Activity.".into());
    }
    drop(data);
    windows_native::reveal(&path).map_err(as_message)
}

#[tauri::command]
fn open_lab(app: AppHandle) -> Result<(), String> {
    let window = app
        .get_webview_window("lab")
        .ok_or_else(|| "The drag test window is unavailable.".to_owned())?;
    window
        .show()
        .and_then(|()| window.set_focus())
        .map_err(|e| e.to_string())
}

fn lab_file(app: &AppHandle) -> Result<PathBuf> {
    let state = app.state::<Desktop>();
    let mut lab = state.lab.lock().unwrap();
    if let Some((_, path)) = &*lab {
        return Ok(path.clone());
    }
    let temp = tempfile::Builder::new()
        .prefix("shiftdrag-drag-test-")
        .tempdir()?;
    let path = temp.path().join("ShiftDrag sample.png");
    let image = image::RgbImage::from_fn(640, 420, |x, y| {
        image::Rgb([(120 + x / 6) as u8, (70 + y / 5) as u8, (200 - x / 8) as u8])
    });
    image.save(&path)?;
    *lab = Some((temp, path.clone()));
    Ok(path)
}

#[tauri::command]
fn native_drag(window: WebviewWindow, path: Option<PathBuf>) -> Result<(), String> {
    if !windows_native::left_down() {
        return Ok(());
    }
    let app = window.app_handle();
    let is_lab = window.label() == "lab";
    let file = if is_lab {
        lab_file(app).map_err(as_message)?
    } else {
        let state = app.state::<Desktop>();
        let data = state.data.lock().unwrap();
        path.filter(|path| {
            window.label() == "shelf" && data.shelf.iter().any(|existing| same_path(existing, path))
        })
        .ok_or_else(|| "The file is no longer on the shelf.".to_owned())?
    };
    if is_lab {
        radial::open(
            app,
            Mode::Convert,
            Vec::new(),
            true,
            windows_native::cursor(),
        )
        .map_err(as_message)?;
    }
    // Enter the OLE modal loop after the WebView2 IPC callback returns.
    windows_native::queue_drag(vec![file]).map_err(as_message)
}

fn from_args(args: &[String], cwd: &Path) -> Vec<PathBuf> {
    args.iter()
        .skip(1)
        .filter(|arg| !arg.starts_with("--"))
        .map(|arg| {
            let path = Path::new(arg);
            if path.is_absolute() {
                path.to_owned()
            } else {
                cwd.join(path)
            }
        })
        .filter(|path| path.is_file() || path.is_dir())
        .collect()
}

pub(super) fn on_drop(app: &AppHandle, label: &str, event: &DragDropEvent) {
    let result = match (label, event) {
        ("wheel", _) => radial::on_drag(app, event),
        ("main", tauri::DragDropEvent::Drop { paths, .. }) => radial::open(
            app,
            Mode::Convert,
            paths.clone(),
            false,
            windows_native::cursor(),
        ),
        ("shelf", tauri::DragDropEvent::Drop { paths, .. }) => {
            shelf_add(app, paths.clone());
            Ok(())
        }
        _ => Ok(()),
    };
    if let Err(error) = result {
        report(app, as_message(error));
    }
}

pub fn gesture(app: &AppHandle, event: Gesture) {
    if let Err(error) = radial::gesture(app, event) {
        report(app, as_message(error));
    }
}

pub fn run() {
    // WebView2 registers its file-drop handlers while Tauri creates the windows.
    let ole = windows_native::Ole::enter();
    let ole_error = ole
        .as_ref()
        .err()
        .map(|error| format!("Windows drag and drop could not start: {error:#}"));
    let app = tauri::Builder::default()
        .manage(Desktop::new())
        .plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            show_main(app);
            let files = from_args(&args, Path::new(&cwd));
            if !files.is_empty() {
                if let Err(error) =
                    radial::open(app, Mode::Convert, files, false, windows_native::cursor())
                {
                    report(app, as_message(error));
                }
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .on_window_event(|window, event| match event {
            WindowEvent::DragDrop(event) => on_drop(window.app_handle(), window.label(), event),
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                if window.label() == "wheel" {
                    let _ = radial::close(window.app_handle());
                } else {
                    let _ = window.hide();
                }
            }
            WindowEvent::Resized(_)
                if window.label() == "main" && window.is_minimized().unwrap_or(false) =>
            {
                let _ = window.hide();
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            desktop_state,
            browse,
            toggle_shortcuts,
            save_preferences,
            choose_folder,
            cancel_job,
            discard_pending,
            run_pending,
            crop_preview,
            open_shelf,
            remove_shelf,
            reveal_output,
            open_lab,
            native_drag,
            radial::wheel_state,
            radial::watch_wheel,
            radial::wheel_change_mode,
            radial::wheel_page,
            radial::wheel_choose,
            radial::wheel_close,
        ])
        .setup(move |app| {
            let handle = app.handle();
            if let Some(error) = ole_error {
                report(handle, error);
            }
            if let Err(error) = windows_native::register_targets(handle) {
                report(
                    handle,
                    format!("Windows file drop targets could not start: {error:#}"),
                );
            }
            let menu = Menu::with_items(
                app,
                &[
                    &MenuItem::with_id(app, "open", "Open ShiftDrag", true, None::<&str>)?,
                    &MenuItem::with_id(app, "browse", "Choose files…", true, None::<&str>)?,
                    &MenuItem::with_id(app, "shelf", "Floating shelf", true, None::<&str>)?,
                    &MenuItem::with_id(
                        app,
                        "pause",
                        "Pause / resume shortcuts",
                        true,
                        None::<&str>,
                    )?,
                    &PredefinedMenuItem::separator(app)?,
                    &MenuItem::with_id(app, "quit", "Quit ShiftDrag", true, None::<&str>)?,
                ],
            )?;
            let mut tray = TrayIconBuilder::with_id("shiftdrag")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .tooltip("ShiftDrag · drag a file and tap Shift")
                .on_menu_event(|app, event| {
                    let result = match event.id().as_ref() {
                        "open" => {
                            show_main(app);
                            Ok(())
                        }
                        "browse" => {
                            show_main(app);
                            open_browse(app, None);
                            Ok(())
                        }
                        "shelf" => show_shelf(app),
                        "pause" => flip_shortcuts(app),
                        "quit" => {
                            quit(app);
                            Ok(())
                        }
                        _ => Ok(()),
                    };
                    if let Err(error) = result {
                        report(app, as_message(error));
                    }
                })
                .on_tray_icon_event(|icon, event| {
                    if matches!(
                        event,
                        TrayIconEvent::Click {
                            button: MouseButton::Left,
                            button_state: MouseButtonState::Up,
                            ..
                        }
                    ) {
                        show_main(icon.app_handle());
                    }
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;
            if let Err(error) = windows_native::install_dispatch(handle) {
                handle
                    .state::<Desktop>()
                    .data
                    .lock()
                    .unwrap()
                    .engine
                    .preferences
                    .enabled = false;
                report(handle, format!("Drag shortcuts unavailable: {error:#}"));
            }
            let args = std::env::args().collect::<Vec<_>>();
            if !args.iter().any(|arg| arg == "--tray") {
                show_main(handle);
            }
            radial::show_initial(handle)?;
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("Could not start ShiftDrag");
    app.run(|_, event| {
        if matches!(event, RunEvent::Exit) {
            windows_native::uninstall_dispatch();
            windows_native::revoke_targets();
        }
    });
}
