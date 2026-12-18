use raw_window_handle::{RawWindowHandle, Win32WindowHandle, WindowHandle};
use serde_json::{json, Value};
use std::{
    cell::RefCell,
    io::{BufRead, BufReader, Write},
    num::NonZeroIsize,
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    sync::mpsc,
};
use windows_sys::Win32::{Foundation::*, UI::WindowsAndMessaging::*};
use wry::{
    dpi::{PhysicalPosition, PhysicalSize},
    Rect as Bounds, WebView, WebViewBuilder,
};
pub const BADGE: u32 = WM_APP + 8;
thread_local! {static WAITING:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};}
pub fn waiting() -> usize {
    WAITING.get()
}
pub fn badge(n: usize) {
    WAITING.set(n)
}
pub const EVENT: u32 = WM_APP + 7;
/// Posted when a page in the panel asks to return to the native workspace view.
pub const CLOSE: u32 = WM_APP + 9;
struct Panel {
    view: WebView,
    // Keeps the service stdin channel open for the life of the panel.
    _input: mpsc::Sender<String>,
    events: mpsc::Receiver<Value>,
    route: Value,
    ready: bool,
    live: usize,
    /// Messages held until the page has loaded.
    queued: Vec<Value>,
}
thread_local! {static PANEL:RefCell<Option<Panel>>=const{RefCell::new(None)};}
fn bounds(hwnd: HWND) -> Bounds {
    let mut rect = RECT::default();
    unsafe {
        GetClientRect(hwnd, &mut rect);
    }
    Bounds {
        position: PhysicalPosition::new(222, 0).into(),
        size: PhysicalSize::new((rect.right - 222).max(1) as u32, rect.bottom.max(1) as u32).into(),
    }
}
pub fn resize(hwnd: HWND) {
    PANEL.with_borrow(|p| {
        if let Some(p) = p {
            let _ = p.view.set_bounds(bounds(hwnd));
        }
    });
}
pub fn hide() {
    PANEL.with_borrow(|p| {
        if let Some(p) = p {
            let _ = p.view.evaluate_script("window.receive?.(['hidden'])");
            let _ = p.view.set_visible(false);
        }
    });
}
pub fn live() -> usize {
    PANEL.with_borrow(|p| p.as_ref().map_or(0, |p| p.live))
}
pub fn close() {
    PANEL.with_borrow_mut(|p| *p = None);
}
fn deliver(p: &Panel, v: &Value) {
    let _ = p.view.evaluate_script(&format!("window.receive({v})"));
}
/// Sends a message to the page now, or once it has loaded.
pub fn post(v: Value) {
    PANEL.with_borrow_mut(|p| {
        if let Some(p) = p {
            if p.ready {
                deliver(p, &v)
            } else {
                p.queued.push(v)
            }
        }
    })
}
/// Shows a workspace report as a readable page instead of a message box.
pub fn report(hwnd: HWND, title: &str, body: &str) -> Result<(), Box<dyn std::error::Error>> {
    show(hwnd, "report", Vec::new())?;
    post(json!(["report", title, body]));
    Ok(())
}
pub fn show(hwnd: HWND, key: &str, scope: Vec<String>) -> Result<(), Box<dyn std::error::Error>> {
    if PANEL.with_borrow(Option::is_none) {
        let panel = create(hwnd)?;
        PANEL.with_borrow_mut(|p| *p = Some(panel));
    }
    PANEL.with_borrow_mut(|p| {
        let p = p.as_mut().unwrap();
        p.route = json!(["select", key, scope]);
        p.view.set_visible(true)?;
        if p.ready {
            deliver(p, &p.route);
        }
        Ok::<_, wry::Error>(())
    })?;
    Ok(())
}
fn create(hwnd: HWND) -> Result<Panel, Box<dyn std::error::Error>> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("chat");
    if !root.join("node_modules/markdown-it").is_dir() {
        return Err("Run npm ci in apps/windows/chat".into());
    }
    let mut child = Command::new("node.exe")
        .arg(root.join("service.cjs"))
        .current_dir(&root)
        .env(
            "FDERA_CLI_BIN",
            std::env::current_exe()?.with_file_name("fdera.exe"),
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .creation_flags(0x08000000)
        .spawn()?;
    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let (input, rx) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in rx {
            if writeln!(stdin, "{line}").is_err() {
                break;
            }
        }
    });
    let (tx, events) = mpsc::channel::<Value>();
    let address = hwnd as usize;
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Ok(v) = serde_json::from_str(&line) {
                if tx.send(v).is_err() {
                    break;
                }
                unsafe {
                    PostMessageW(address as HWND, EVENT, 0, 0);
                }
            }
        }
        let _ = child.wait();
        if tx
            .send(json!([
                "error",
                0,
                "Session service stopped. Restart Fdera."
            ]))
            .is_ok()
        {
            unsafe {
                PostMessageW(address as HWND, EVENT, 0, 0);
            }
        }
    });
    let sender = input.clone();
    let raw = Win32WindowHandle::new(NonZeroIsize::new(hwnd as isize).unwrap());
    // The dashboard owns this handle until WM_DESTROY, where the panel is dropped.
    let parent = unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(raw)) };
    let view = WebViewBuilder::new()
        .with_bounds(bounds(hwnd))
        .with_custom_protocol("fdera".into(), move |_, req| {
            let file = req.uri().path().trim_start_matches('/');
            let kind = match file {
                "index.html" => "text/html",
                "style.css" | "node_modules/@xterm/xterm/css/xterm.css" => "text/css",
                "control.js"
                | "dialog.js"
                | "worktrees.js"
                | "rooms.js"
                | "bridge.js"
                | "queue.js"
                | "ui.js"
                | "node_modules/@xterm/xterm/lib/xterm.js"
                | "node_modules/@xterm/addon-fit/lib/addon-fit.js"
                | "node_modules/markdown-it/dist/browser/markdown-it.umd.min.js" => {
                    "text/javascript"
                }
                _ => {
                    return wry::http::Response::builder()
                        .status(404)
                        .body(Vec::new().into())
                        .unwrap()
                }
            };
            wry::http::Response::builder()
                .header("Content-Type", format!("{kind}; charset=utf-8"))
                .header("Cache-Control", "no-store")
                .body(std::fs::read(root.join(file)).unwrap_or_default().into())
                .unwrap()
        })
        .with_navigation_handler(|url| {
            url == "http://fdera.localhost/index.html" || url == "fdera://localhost/index.html"
        })
        .with_url("fdera://localhost/index.html")
        .with_ipc_handler(move |req| {
            if let Ok(v) = serde_json::from_str::<Value>(req.body()) {
                if v[0] == "badge" {
                    let n = v[1].as_u64().unwrap_or(0) as usize;
                    if n != waiting() {
                        unsafe {
                            PostMessageW(address as HWND, BADGE, n, 0);
                        }
                    }
                }
                if v[0] == "close" {
                    unsafe {
                        PostMessageW(address as HWND, CLOSE, 0, 0);
                    }
                }
                if matches!(
                    v[0].as_str(),
                    Some(
                        "coordinate"
                            | "models"
                            | "cleanup"
                            | "room"
                            | "decision"
                            | "usage"
                            | "init"
                            | "history"
                            | "answer"
                            | "open"
                            | "resize"
                            | "input"
                    )
                ) {
                    let _ = sender.send(v.to_string());
                }
            }
        })
        .build_as_child(&parent)?;
    Ok(Panel {
        view,
        _input: input,
        events,
        route: Value::Null,
        ready: false,
        live: 0,
        queued: Vec::new(),
    })
}
pub fn event(_hwnd: HWND) {
    let Some(v) = PANEL.with_borrow(|p| p.as_ref()?.events.try_recv().ok()) else {
        return;
    };
    // Confirmations are shown by the page itself, with labelled buttons.
    PANEL.with_borrow_mut(|p| {
        if let Some(p) = p {
            if v[0] == "live" {
                p.live = v[1].as_u64().unwrap_or(0) as usize;
                return;
            }
            deliver(p, &v);
            if !p.ready && v[0] == "list" {
                p.ready = true;
                deliver(p, &p.route);
                for queued in std::mem::take(&mut p.queued) {
                    deliver(p, &queued);
                }
            }
        }
    })
}
