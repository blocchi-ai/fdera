// Read only the labels and values of Claude Desktop's visible usage controls.
// No clicks, foreground changes, credential access or network requests.
#[cfg(windows)]
mod desktop {
    use serde_json::{json, Value};
    use windows::{
        core::{Result, PWSTR},
        Win32::{
            Foundation::*,
            System::{Com::*, Threading::*, Variant::VARIANT},
            UI::{Accessibility::*, WindowsAndMessaging::*},
        },
    };
    unsafe fn sample(hwnd: HWND) -> Result<Vec<Value>> {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)?;
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let check = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut n,
        );
        let _ = CloseHandle(process);
        check?;
        if !String::from_utf16_lossy(&buf[..n as usize])
            .to_lowercase()
            .ends_with(r"\claude.exe")
        {
            return Ok(vec![]);
        }
        let ui: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let root = ui.ElementFromHandle(hwnd)?;
        let mut result = Vec::new();
        for control in [UIA_ProgressBarControlTypeId, UIA_ButtonControlTypeId] {
            let condition =
                ui.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(control.0))?;
            let items = root.FindAll(TreeScope_Descendants, &condition)?;
            for i in 0..items.Length()? {
                let item = items.GetElement(i)?;
                let Ok(name) = item.CurrentName() else {
                    continue;
                };
                let name = name.to_string();
                if name.starts_with("Usage: ") && name.len() < 200 {
                    result.push(json!({"usage":name}));
                } else if matches!(
                    name.as_str(),
                    "5-hour limit" | "Weekly · all models" | "Weekly · Sonnet only"
                ) {
                    if let Ok(meter) = item.GetCurrentPatternAs::<IUIAutomationRangeValuePattern>(
                        UIA_RangeValuePatternId,
                    ) {
                        let reset = ui
                            .ControlViewWalker()
                            .and_then(|walker| walker.GetPreviousSiblingElement(&item))
                            .and_then(|el| el.CurrentName())
                            .ok()
                            .map(|s| s.to_string())
                            .filter(|text| text.starts_with("Resets ") && text.len() < 80);
                        result.push(
                            json!({"label":name,"used":meter.CurrentValue()?,"resetText":reset}),
                        );
                    }
                }
            }
        }
        Ok(result)
    }
    pub unsafe fn read() -> Result<Vec<Value>> {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        unsafe extern "system" fn visit(hwnd: HWND, param: LPARAM) -> windows::core::BOOL {
            let mut title = [0u16; 32];
            if IsWindowVisible(hwnd).as_bool()
                && GetWindowTextW(hwnd, &mut title) == 6
                && String::from_utf16_lossy(&title[..6]) == "Claude"
            {
                if let Ok(rows) = sample(hwnd) {
                    if !rows.is_empty() {
                        *(param.0 as *mut Vec<Value>) = rows;
                        return false.into();
                    }
                }
            }
            true.into()
        }
        let mut rows = Vec::<Value>::new();
        let _ = EnumWindows(Some(visit), LPARAM(&mut rows as *mut _ as isize));
        Ok(rows)
    }
}
fn main() {
    #[cfg(windows)]
    println!(
        "{}",
        serde_json::json!(unsafe { desktop::read() }.unwrap_or_default())
    );
}
