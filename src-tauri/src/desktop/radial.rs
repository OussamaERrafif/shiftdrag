use super::{as_message, log, report, select, Desktop};
use crate::{
    catalog::{Mode, Operation},
    wheel::{self, Wheel},
    windows_native::{self, Gesture},
};
use anyhow::{anyhow, Result};
use serde::Serialize;
use std::{path::PathBuf, time::Duration};
use tauri::{ipc::Channel, AppHandle, DragDropEvent, Manager, PhysicalPosition, WebviewWindow};
use windows::Win32::Foundation::POINT;

pub(super) struct OpenWheel {
    wheel: Wheel,
    session: u64,
    selected: Option<usize>,
    builds: usize,
    drag_events: usize,
    selection_changes: usize,
    applied: bool,
}

#[derive(Clone, Serialize)]
pub(super) struct WheelView {
    mode: Mode,
    external: bool,
    glass: bool,
    page: usize,
    pages: usize,
    items: Vec<Operation>,
    count: usize,
    file_label: String,
    selected: Option<usize>,
    session: u64,
    revision: u64,
}

impl OpenWheel {
    pub(super) fn new(
        mode: Mode,
        files: Vec<PathBuf>,
        external: bool,
        session: u64,
        engine: &crate::engine::Engine,
    ) -> Self {
        Self {
            wheel: Wheel::new(
                mode,
                files,
                external,
                engine.preferences.glass,
                0,
                &engine.engines,
            ),
            session,
            selected: None,
            builds: 1,
            drag_events: 0,
            selection_changes: 0,
            applied: false,
        }
    }

    fn snapshot(&self) -> WheelView {
        let count = self.wheel.files.len();
        let file_label = match count {
            0 => "RELEASE KEY · KEEP DRAGGING".to_owned(),
            1 if self.wheel.files[0].is_dir() => "FOLDER".to_owned(),
            1 => {
                let ext = crate::catalog::extension(&self.wheel.files[0]).to_uppercase();
                if ext.is_empty() {
                    "FILE".to_owned()
                } else {
                    format!("{ext} FILE")
                }
            }
            _ => format!("{count} FILES"),
        };
        WheelView {
            mode: self.wheel.mode,
            external: self.wheel.external,
            glass: self.wheel.glass,
            page: self.wheel.page,
            pages: self.wheel.pages(),
            items: self.wheel.current().to_vec(),
            count,
            file_label,
            selected: self.selected,
            session: self.session,
            revision: self.wheel.revision,
        }
    }

    fn select(&mut self, index: Option<usize>) -> bool {
        if self.selected == index {
            return false;
        }
        self.selected = index;
        self.selection_changes += 1;
        true
    }
}

pub(super) fn open(
    app: &AppHandle,
    mode: Mode,
    files: Vec<PathBuf>,
    external: bool,
    anchor: POINT,
) -> Result<()> {
    let window = app
        .get_webview_window("wheel")
        .ok_or_else(|| anyhow!("The ShiftDrag wheel is unavailable."))?;
    let state = app.state::<Desktop>();
    close(app)?;
    {
        let data = state.data.lock().unwrap();
        let mut current = state.wheel.lock().unwrap();
        let session = state.next();
        *current = Some(OpenWheel::new(mode, files, external, session, &data.engine));
    }
    if let Err(error) = windows_native::place_wheel(&window, anchor, external) {
        let _ = close(app);
        return Err(error);
    }
    publish(app);
    Ok(())
}

pub(super) fn show_initial(app: &AppHandle) -> Result<()> {
    if snapshot(app).is_some() {
        let window = app
            .get_webview_window("wheel")
            .ok_or_else(|| anyhow!("The ShiftDrag wheel is unavailable."))?;
        windows_native::place_wheel(&window, windows_native::cursor(), false)?;
        publish(app);
    }
    Ok(())
}

fn snapshot(app: &AppHandle) -> Option<WheelView> {
    app.state::<Desktop>()
        .wheel
        .lock()
        .unwrap()
        .as_ref()
        .map(OpenWheel::snapshot)
}

fn publish(app: &AppHandle) {
    let channel = app.state::<Desktop>().wheel_updates.lock().unwrap().clone();
    if let Some(channel) = channel {
        let _ = channel.send(snapshot(app));
    }
}

pub(super) fn close(app: &AppHandle) -> Result<()> {
    windows_native::hide_wheel_surface();
    let state = app.state::<Desktop>();
    let current = state.wheel.lock().unwrap().take();
    if let Some(open) = current {
        log(
            &state.home,
            "wheel-diagnostics.log",
            &format!(
                "external={} glass={} builds={} dragEvents={} selectionChanges={} applied={}",
                open.wheel.external,
                open.wheel.glass,
                open.builds,
                open.drag_events,
                open.selection_changes,
                open.applied
            ),
        );
    }
    if let Some(window) = app.get_webview_window("wheel") {
        window.hide()?;
    }
    publish(app);
    Ok(())
}

fn update(app: &AppHandle, session: Option<u64>, event: Gesture) {
    let state = app.state::<Desktop>();
    let engines = state.data.lock().unwrap().engine.engines.clone();
    let changed = {
        let mut current = state.wheel.lock().unwrap();
        let Some(menu) = current
            .as_mut()
            .filter(|menu| session.is_none_or(|id| menu.session == id))
        else {
            return;
        };
        let changed = match event {
            Gesture::Mode { mode, .. } => menu.wheel.update_mode(mode, &engines),
            Gesture::Page(direction) => menu.wheel.change_page(direction),
            _ => false,
        };
        if changed {
            menu.selected = None;
            menu.builds += 1;
        }
        changed
    };
    if changed {
        publish(app);
    }
}

fn apply(app: &AppHandle, session: u64, revision: u64, index: usize, external: bool) -> Result<()> {
    let state = app.state::<Desktop>();
    let (files, operation) = {
        let mut current = state.wheel.lock().unwrap();
        let Some(menu) = current.as_mut().filter(|menu| {
            menu.session == session
                && menu.wheel.revision == revision
                && menu.wheel.external == external
                && !menu.applied
        }) else {
            return Ok(());
        };
        let Some(operation) = menu.wheel.current().get(index).cloned() else {
            return Ok(());
        };
        if menu.wheel.files.is_empty() {
            return Ok(());
        }
        menu.applied = true;
        (menu.wheel.files.clone(), operation)
    };
    close(app)?;
    select(app, files, operation)
}

pub(super) fn gesture(app: &AppHandle, event: Gesture) -> Result<()> {
    let state = app.state::<Desktop>();
    let current = state
        .wheel
        .lock()
        .unwrap()
        .as_ref()
        .map(|menu| (menu.session, menu.wheel.external));
    match event {
        Gesture::Escape if current.is_some_and(|(_, external)| external) => close(app)?,
        Gesture::Released => {
            if let Some((session, true)) = current {
                let handle = app.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    std::thread::sleep(Duration::from_millis(350));
                    let app = handle.clone();
                    let _ = handle.run_on_main_thread(move || {
                        if snapshot(&app).is_some_and(|menu| menu.session == session)
                            && !windows_native::left_down()
                        {
                            let _ = close(&app);
                        }
                    });
                });
            }
        }
        Gesture::Mode { mode, dragged } => {
            if !state.data.lock().unwrap().engine.preferences.enabled {
                return Ok(());
            }
            match current {
                Some((_, true)) => update(app, None, event),
                None if dragged && windows_native::left_down() => {
                    open(app, mode, Vec::new(), true, windows_native::cursor())?
                }
                _ => {}
            }
        }
        Gesture::Page(_) if current.is_some_and(|(_, external)| external) => {
            update(app, None, event)
        }
        _ => {}
    }
    Ok(())
}

pub(super) fn on_drag(app: &AppHandle, event: &DragDropEvent) -> Result<()> {
    let state = app.state::<Desktop>();
    let scale = app
        .get_webview_window("wheel")
        .and_then(|window| window.scale_factor().ok())
        .unwrap_or(1.0);
    let paths = match event {
        DragDropEvent::Enter { paths, .. } | DragDropEvent::Drop { paths, .. } => Some(paths),
        _ => None,
    };
    let position: Option<&PhysicalPosition<f64>> = match event {
        DragDropEvent::Enter { position, .. }
        | DragDropEvent::Over { position }
        | DragDropEvent::Drop { position, .. } => Some(position),
        _ => None,
    };
    let engines = paths.map(|_| state.data.lock().unwrap().engine.engines.clone());
    let (changed, commit, session) = {
        let mut current = state.wheel.lock().unwrap();
        let Some(menu) = current.as_mut().filter(|menu| menu.wheel.external) else {
            return Ok(());
        };
        menu.drag_events += 1;
        let rebuild = match (paths, engines.as_ref()) {
            (Some(paths), Some(engines)) if !paths.is_empty() => {
                menu.wheel.bind(paths.clone(), engines)
            }
            _ => false,
        };
        if rebuild {
            menu.builds += 1;
        }
        let index = position.and_then(|point| {
            wheel::hit(point.x / scale, point.y / scale, menu.wheel.current().len())
        });
        let changed = menu.select(index);
        (
            changed || rebuild,
            index
                .filter(|_| paths.is_some_and(|paths| !paths.is_empty()))
                .map(|index| (menu.wheel.revision, index)),
            menu.session,
        )
    };
    if matches!(event, DragDropEvent::Drop { .. }) {
        let handle = app.clone();
        app.run_on_main_thread(move || {
            if let Some((revision, index)) = commit {
                if let Err(error) = apply(&handle, session, revision, index, true) {
                    report(&handle, as_message(error));
                }
            } else if snapshot(&handle).is_some_and(|current| current.session == session) {
                let _ = close(&handle);
            }
        })?;
    } else if changed {
        publish(app);
    }
    Ok(())
}

#[tauri::command]
pub(super) fn wheel_state(app: AppHandle) -> Option<WheelView> {
    snapshot(&app)
}

#[tauri::command]
pub(super) fn watch_wheel(
    window: WebviewWindow,
    updates: Channel<Option<WheelView>>,
) -> Result<(), String> {
    if window.label() != "wheel" {
        return Err("The wheel updates belong to the wheel window.".into());
    }
    let app = window.app_handle();
    *app.state::<Desktop>().wheel_updates.lock().unwrap() = Some(updates);
    publish(app);
    Ok(())
}

#[tauri::command]
pub(super) fn wheel_change_mode(app: AppHandle, session: u64, mode: Mode) {
    update(
        &app,
        Some(session),
        Gesture::Mode {
            mode,
            dragged: false,
        },
    );
}

#[tauri::command]
pub(super) fn wheel_page(app: AppHandle, session: u64, direction: i32) {
    update(&app, Some(session), Gesture::Page(direction));
}

#[tauri::command]
pub(super) fn wheel_choose(
    app: AppHandle,
    session: u64,
    revision: u64,
    index: usize,
) -> Result<(), String> {
    apply(&app, session, revision, index, false).map_err(as_message)
}

#[tauri::command]
pub(super) fn wheel_close(app: AppHandle, session: u64) -> Result<(), String> {
    if snapshot(&app).is_some_and(|menu| menu.session == session) {
        close(&app).map_err(as_message)?;
    }
    Ok(())
}
