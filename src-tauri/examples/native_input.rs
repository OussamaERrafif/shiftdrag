#[cfg(windows)]
mod driver {
    use anyhow::{anyhow, bail, Result};
    use std::{
        thread::sleep,
        time::{Duration, Instant},
    };
    use windows::{
        core::PCWSTR,
        Win32::{
            Foundation::{HWND, LPARAM, POINT, WPARAM},
            Graphics::Gdi::ClientToScreen,
            UI::{
                Input::KeyboardAndMouse::{
                    GetAsyncKeyState, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD,
                    INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MAPVK_VK_TO_VSC,
                    MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
                    MOUSEEVENTF_MOVE, MOUSEEVENTF_VIRTUALDESK, MOUSEINPUT, MOUSE_EVENT_FLAGS,
                    VIRTUAL_KEY, VK_LMENU, VK_LSHIFT,
                },
                WindowsAndMessaging::{
                    FindWindowW, GetAncestor, GetCursorPos, GetSystemMetrics,
                    GetWindowThreadProcessId, IsWindowVisible, PostMessageW, SetCursorPos,
                    SetForegroundWindow, SetProcessDPIAware, ShowWindow, WindowFromPoint, GA_ROOT,
                    SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
                    SW_MINIMIZE, WM_CLOSE,
                },
            },
        },
    };

    fn window(title: &str, process: u32) -> Result<HWND> {
        let title = title.encode_utf16().chain([0]).collect::<Vec<_>>();
        let window = unsafe { FindWindowW(PCWSTR::null(), PCWSTR(title.as_ptr()))? };
        let mut owner = 0;
        unsafe {
            GetWindowThreadProcessId(window, Some(&mut owner));
        }
        if owner != process {
            bail!("Another ShiftDrag process owns the target window");
        }
        Ok(window)
    }

    fn wait_visibility(window: HWND, visible: bool) -> Result<()> {
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end {
            if unsafe { IsWindowVisible(window).as_bool() } == visible {
                return Ok(());
            }
            sleep(Duration::from_millis(25));
        }
        bail!(
            "The window did not become {}",
            if visible { "visible" } else { "hidden" }
        )
    }

    fn screen(window: HWND, x: i32, y: i32) -> Result<POINT> {
        let mut point = POINT { x, y };
        if !unsafe { ClientToScreen(window, &mut point).as_bool() } {
            bail!("Could not locate the window on screen");
        }
        Ok(point)
    }

    fn send(inputs: &[INPUT]) -> Result<()> {
        if unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) } as usize
            != inputs.len()
        {
            bail!("Windows rejected the smoke-test input");
        }
        Ok(())
    }

    fn mouse(flags: MOUSE_EVENT_FLAGS, position: Option<POINT>) -> Result<()> {
        let mut event = MOUSEINPUT {
            dwFlags: flags,
            ..Default::default()
        };
        if let Some(point) = position {
            let absolute = |position: i32, origin: i32, length: i32| {
                ((i64::from(position - origin) * 65_536 + i64::from(length / 2))
                    / i64::from(length.max(1)))
                .clamp(0, 65_535) as i32
            };
            unsafe {
                event.dx = absolute(
                    point.x,
                    GetSystemMetrics(SM_XVIRTUALSCREEN),
                    GetSystemMetrics(SM_CXVIRTUALSCREEN),
                );
                event.dy = absolute(
                    point.y,
                    GetSystemMetrics(SM_YVIRTUALSCREEN),
                    GetSystemMetrics(SM_CYVIRTUALSCREEN),
                );
            }
            event.dwFlags |= MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
        }
        send(&[INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 { mi: event },
        }])
    }

    fn tap(key: VIRTUAL_KEY) -> Result<()> {
        let scan = unsafe { MapVirtualKeyW(u32::from(key.0), MAPVK_VK_TO_VSC) } as u16;
        let inputs = [Default::default(), KEYEVENTF_KEYUP].map(|flags| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wScan: scan,
                    dwFlags: flags | KEYEVENTF_SCANCODE,
                    ..Default::default()
                },
            },
        });
        send(&inputs[..1])?;
        sleep(Duration::from_millis(85));
        let down = unsafe { GetAsyncKeyState(i32::from(key.0)) < 0 };
        send(&inputs[1..])?;
        if !down {
            bail!("Windows did not hold the requested modifier (VK {})", key.0);
        }
        sleep(Duration::from_millis(100));
        Ok(())
    }

    fn file_drag(process: u32, from_shelf: bool, x: i32, y: i32, scale: f64) -> Result<()> {
        if !(0.5..=4.0).contains(&scale) {
            bail!("Invalid display scale");
        }
        let title = if from_shelf {
            "ShiftDrag · Floating shelf"
        } else {
            "ShiftDrag · Drag test"
        };
        let source = window(title, process)?;
        let wheel = window("ShiftDrag wheel", process)?;
        let surface = window("ShiftDrag drop surface", process)?;
        wait_visibility(source, true)?;
        let mut previous = POINT::default();
        unsafe {
            GetCursorPos(&mut previous)?;
        }
        struct Restore(POINT);
        impl Drop for Restore {
            fn drop(&mut self) {
                let _ = mouse(MOUSEEVENTF_LEFTUP, None);
                unsafe {
                    let _ = SetCursorPos(self.0.x, self.0.y);
                }
            }
        }
        let _restore = Restore(previous);
        let start = screen(source, x, y)?;
        unsafe {
            let _ = SetForegroundWindow(source);
            if GetAncestor(WindowFromPoint(start), GA_ROOT) != source {
                bail!(
                    "The drag test window is covered at the sample position ({}, {})",
                    start.x,
                    start.y
                );
            }
        }
        mouse(MOUSEEVENTF_LEFTDOWN, Some(start))?;
        sleep(Duration::from_millis(100));
        mouse(
            MOUSEEVENTF_MOVE,
            Some(POINT {
                x: start.x + 18,
                y: start.y + 12,
            }),
        )?;
        if from_shelf {
            sleep(Duration::from_millis(300));
            tap(VK_LSHIFT)?;
        }
        wait_visibility(wheel, true)?;
        wait_visibility(surface, true)?;
        sleep(Duration::from_millis(225));
        for key in [VK_LMENU, VK_LSHIFT] {
            tap(key)?;
        }
        let target = screen(
            wheel,
            (190.0 * scale).round() as i32,
            (66.0 * scale).round() as i32,
        )?;
        unsafe {
            if GetAncestor(WindowFromPoint(target), GA_ROOT) != surface {
                bail!(
                    "The wheel is covered at the drop position ({}, {})",
                    target.x,
                    target.y
                );
            }
        }
        mouse(MOUSEEVENTF_MOVE, Some(target))?;
        sleep(Duration::from_millis(250));
        mouse(MOUSEEVENTF_LEFTUP, None)?;
        wait_visibility(wheel, false)?;
        wait_visibility(surface, false)
    }

    pub fn main() -> Result<()> {
        unsafe {
            let _ = SetProcessDPIAware();
        }
        let mut args = std::env::args().skip(1);
        let process = args
            .next()
            .ok_or_else(|| anyhow!("Missing process ID"))?
            .parse::<u32>()?;
        match args.next().as_deref() {
            Some(command @ ("ole" | "ole-shelf")) => {
                let mut parse = || {
                    args.next()
                        .ok_or_else(|| anyhow!("Missing position argument"))
                };
                file_drag(
                    process,
                    command == "ole-shelf",
                    parse()?.parse()?,
                    parse()?.parse()?,
                    parse()?.parse()?,
                )
            }
            Some("minimize") => {
                let main = window("ShiftDrag", process)?;
                unsafe {
                    let _ = ShowWindow(main, SW_MINIMIZE);
                }
                wait_visibility(main, false)
            }
            Some(command @ ("close" | "close-shelf")) => {
                let title = if command == "close-shelf" {
                    "ShiftDrag · Floating shelf"
                } else {
                    "ShiftDrag"
                };
                let target = window(title, process)?;
                unsafe {
                    PostMessageW(Some(target), WM_CLOSE, WPARAM(0), LPARAM(0))?;
                }
                wait_visibility(target, false)
            }
            Some("visible") => wait_visibility(window("ShiftDrag", process)?, true),
            _ => bail!("Choose an input check"),
        }
    }
}

#[cfg(windows)]
fn main() -> anyhow::Result<()> {
    driver::main()
}

#[cfg(not(windows))]
fn main() {}
