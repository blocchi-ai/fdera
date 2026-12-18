#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() {
    eprintln!("Use fdera-desktop on this platform.");
}

#[cfg(windows)]
fn main() {
    dashboard::run();
}

#[cfg(windows)]
mod panel;
#[cfg(windows)]
mod dashboard {
    use super::panel;
    use fdera_core::{recent,coordination, policy, projects, queue, release, workboard};
    use std::{
        cell::RefCell,
        ptr::{null, null_mut},
        sync::Mutex,
    };
    use windows_sys::Win32::{
        Foundation::*, Graphics::Gdi::*, System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    };

    const BG: u32 = 0x171310;
    const SIDE: u32 = 0x211d19;
    const PANEL: u32 = 0x29241f;
    const WHITE: u32 = 0xfaf7f4;
    const DIM: u32 = 0xb8a99d;
    const MINT: u32 = 0xc3e66b;
    const GOLD: u32 = 0x75bafa;
    const LILAC: u32 = 0xffbba9;
    pub(super) fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }
    /// Shows a task dialog with clearly labelled choices. Returns the 1-based
    /// index of the chosen button, or 0 when the user cancels or closes it.
    unsafe fn choose(hwnd: HWND, heading: &str, text: &str, buttons: &[&str], warn: bool) -> usize {
        use windows_sys::Win32::UI::Controls::*;
        let title = wide("Fdera");
        let heading_w = wide(heading);
        let text_w = wide(text);
        let labels: Vec<Vec<u16>> = buttons.iter().map(|b| wide(b)).collect();
        let items: Vec<TASKDIALOG_BUTTON> = labels
            .iter()
            .enumerate()
            .map(|(i, l)| TASKDIALOG_BUTTON { nButtonID: 100 + i as i32, pszButtonText: l.as_ptr() })
            .collect();
        let mut config = TASKDIALOGCONFIG {
            cbSize: std::mem::size_of::<TASKDIALOGCONFIG>() as u32,
            hwndParent: hwnd,
            dwFlags: TDF_ALLOW_DIALOG_CANCELLATION
                | TDF_POSITION_RELATIVE_TO_WINDOW
                | if buttons.len() > 1 { TDF_USE_COMMAND_LINKS } else { 0 },
            dwCommonButtons: if buttons.is_empty() { TDCBF_OK_BUTTON } else { TDCBF_CANCEL_BUTTON },
            pszWindowTitle: title.as_ptr(),
            pszMainInstruction: heading_w.as_ptr(),
            pszContent: text_w.as_ptr(),
            cButtons: items.len() as u32,
            pButtons: items.as_ptr(),
            nDefaultButton: if buttons.is_empty() { IDOK } else { IDCANCEL },
            cxWidth: 300,
            ..Default::default()
        };
        if warn {
            config.Anonymous1.pszMainIcon = TD_WARNING_ICON;
        }
        let mut pressed = 0;
        if TaskDialogIndirect(&config, &mut pressed, null_mut(), null_mut()) >= 0 {
            return if pressed >= 100 { (pressed - 99) as usize } else { 0 };
        }
        // Common controls v6 unavailable: fall back to a message box and a labelled menu.
        let body = format!("{heading}\n\n{text}");
        if buttons.is_empty() {
            MessageBoxW(hwnd, wide(&body).as_ptr(), title.as_ptr(), MB_OK);
            return 0;
        }
        if MessageBoxW(hwnd, wide(&body).as_ptr(), title.as_ptr(), MB_OKCANCEL | MB_DEFBUTTON2) != IDOK {
            return 0;
        }
        if buttons.len() == 1 { 1 } else { menu(hwnd, buttons) }
    }
    /// Informational dialog with a short heading and the detail below it.
    unsafe fn notify(hwnd: HWND, heading: &str, text: &str) {
        choose(hwnd, heading, text, &[], false);
    }
    /// One labelled confirm button plus Cancel.
    unsafe fn confirm(hwnd: HWND, heading: &str, text: &str, action: &str, warn: bool) -> bool {
        choose(hwnd, heading, text, &[action], warn) == 1
    }
    /// Sends the current repository inventory to the Worktrees page.
    fn push_worktrees(state: &State) {
        if state.chat.as_deref() == Some("worktrees") {
            if let Ok(v) = serde_json::to_value(&state.data) {
                panel::post(serde_json::json!(["worktrees", v]));
            }
        }
    }
    fn settings() -> std::path::PathBuf {
        std::env::current_exe()
            .unwrap()
            .with_file_name("projects.json")
    }
    fn saved() -> Vec<String> {
        std::fs::read(settings())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_else(|| std::env::args().skip(1).collect())
    }
    #[derive(Clone)]
    enum Action {
        Select(Option<String>),
        Refresh,
        Filter(bool),
        Inbox,
        Board,
        WorkItem(i64),
        NewItem(String), Recent, Provider(usize), Coordination,
        ReleaseEvidence(String),
        CleanupPreview,
        ReleasePlan(String),
        Review(i64),
        Edit,
        Save,
        Cancel,
        Scroll(i32),
        Details(String), Chat(String),
    }
    #[derive(Default)]
    struct State {
        data: projects::Inventory,
        board: workboard::Board,
        worktrees: bool,
        requests: Vec<queue::Request>,
        selected: Option<String>,
        dirty: bool,
        inbox: bool,
        editing: bool,
        chat: Option<String>,
        answer_question: Option<i64>,
        correction:Option<i64>,retry:Option<String>,new_item:Option<String>,
        loading_history:bool,
        instruction_item: Option<i64>,
        report_busy: Option<&'static str>, recent:bool, provider:Option<usize>, history:Vec<recent::Row>, issues:Vec<String>,
        busy: bool,
        scroll: i32,
        limit: i32,
        buttons: Vec<(RECT, Action)>,
    }
    thread_local! {static STATE:RefCell<State>=RefCell::new(State::default());}
    const REPORT_READY: u32 = WM_APP + 1;
    static REPORT: Mutex<Option<(String,String)>> = Mutex::new(None);
    unsafe fn report(hwnd: HWND, title: &'static str, job: impl FnOnce() -> String + Send + 'static) {
        if let Some(active)=STATE.with(|s|s.borrow().report_busy){
            notify(hwnd,&format!("{} is still running",active.trim_start_matches("Fdera · ")),"No new action started. Try again when it finishes.");
            return;
        }
        STATE.with(|s|s.borrow_mut().report_busy=Some(title));
        InvalidateRect(hwnd,null(),0);
        let address=hwnd as usize;
        std::thread::spawn(move || {
            let body=std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)).unwrap_or_else(|_|"Report failed unexpectedly".into());
            *REPORT.lock().unwrap()=Some((title.into(),body));
            PostMessageW(address as HWND,REPORT_READY,0,0);
        });
    }
    const HISTORY_READY:u32=WM_APP+2;
    static HISTORY: Mutex<Option<(Vec<recent::Row>,Vec<String>)>>=Mutex::new(None);
    unsafe fn history(hwnd:HWND){
        if STATE.with(|s|std::mem::replace(&mut s.borrow_mut().loading_history,true)){return}
        let address=hwnd as usize;
        std::thread::spawn(move||{
            *HISTORY.lock().unwrap()=Some(recent::scan());
            PostMessageW(address as HWND,HISTORY_READY,0,0);
        });
    }
    const LOCAL_READY:u32=WM_APP+3;
    static LOCAL: Mutex<Option<(projects::Inventory,Vec<queue::Request>)>>=Mutex::new(None);
    static READY: Mutex<Option<(projects::Inventory, workboard::Board, Vec<queue::Request>)>> = Mutex::new(None);
    unsafe fn refresh(hwnd: HWND) {
        if STATE.with(|s|s.borrow().recent){history(hwnd);return;}
        if STATE.with(|state| std::mem::replace(&mut state.borrow_mut().busy, true)) {
            return;
        }
        InvalidateRect(hwnd, null(), 0);
        let address = hwnd as usize;
        std::thread::spawn(move || {
            let mut data = projects::inventory(&saved());
            *LOCAL.lock().unwrap()=Some((projects::Inventory{projects:data.projects.iter().map(|p|projects::Project{path:p.path.clone(),trees:p.trees.clone()}).collect(),errors:data.errors.clone()},queue::list().unwrap_or_default()));
            PostMessageW(address as HWND,LOCAL_READY,0,0);
            let board = workboard::scan(&data);
            let rows = queue::list().unwrap_or_else(|e| {
                data.errors.push(format!("Inbox: {e}"));
                vec![]
            });
            *READY.lock().unwrap() = Some((data, board, rows));
            PostMessageW(address as HWND, WM_APP, 0, 0);
        });
    }
    struct Canvas {
        dc: HDC,
    }
    impl Canvas {
        unsafe fn rect(&self, x: i32, y: i32, w: i32, h: i32, color: u32, r: i32) {
            let brush = CreateSolidBrush(color);
            let old = SelectObject(self.dc, brush);
            RoundRect(self.dc, x, y, x + w + 1, y + h + 1, r, r);
            SelectObject(self.dc, old);
            DeleteObject(brush);
        }
        unsafe fn text(&self, x: i32, y: i32, w: i32, size: i32, color: u32, bold: bool, s: &str) {
            let font = CreateFontW(
                -size,
                0,
                0,
                0,
                if bold { 600 } else { 400 },
                0,
                0,
                0,
                1,
                0,
                0,
                5,
                0,
                wide("Segoe UI").as_ptr(),
            );
            let old = SelectObject(self.dc, font);
            SetTextColor(self.dc, color);
            let mut bounds = RECT {
                left: x,
                top: y,
                right: x + w,
                bottom: y + size + 10,
            };
            DrawTextW(
                self.dc,
                wide(s).as_ptr(),
                -1,
                &mut bounds,
                DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
            );
            SelectObject(self.dc, old);
            DeleteObject(font);
        }
    }
    fn hit(state: &mut State, x: i32, y: i32, w: i32, h: i32, action: Action) {
        state.buttons.push((
            RECT {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            action,
        ));
    }
    unsafe fn paint(hwnd: HWND, state: &mut State) {
        let mut ps = PAINTSTRUCT::default();
        let screen = BeginPaint(hwnd, &mut ps);
        let mut bounds = RECT::default();
        GetClientRect(hwnd, &mut bounds);
        let (width, height) = (bounds.right, bounds.bottom);
        let dc = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, width, height);
        let old = SelectObject(dc, bitmap);
        SelectObject(dc, GetStockObject(NULL_PEN));
        SetBkMode(dc, TRANSPARENT as i32);
        let c = Canvas { dc };
        c.rect(0, 0, width, height, BG, 0);
        c.rect(0, 0, 222, height, SIDE, 0);
        c.rect(24, 28, 34, 34, MINT, 14);
        c.text(34, 30, 24, 23, BG, true, "F");
        c.text(70, 27, 140, 25, WHITE, true, "Fdera");
        state.buttons.clear();
        let scope=state.selected.clone();
        let inbox:std::collections::HashSet<_>=state.requests.iter().filter(|r|recent::matches(&state.data,scope.as_deref(),&r.repo)).map(|r|r.id).collect();
        let pending = state
            .requests
            .iter()
            .filter(|r| inbox.contains(&r.id) && !r.deferred && r.state == "pending")
            .count();
        let pane=state.chat.as_deref();
        c.text(28,79,180,12,DIM,true,"CONVERSATIONS");
        for (i, (label, active, action)) in [
            ("Coordinator".to_owned(),pane==Some("control"),Action::Chat("control".into())),
            (if panel::waiting()>0{format!("Master queue    {}",panel::waiting())}else{"Master queue".to_owned()},pane==Some("queue"),Action::Chat("queue".into())),
            ("Sessions".to_owned(),pane.is_some()&&!matches!(pane,Some("queue"|"control"|"worktrees"|"report"))||state.recent,Action::Chat("sessions".into())),
            ("Work board".to_owned(),pane.is_none()&&!state.inbox&&!state.worktrees&&!state.recent,Action::Board),
            ("Worktrees".to_owned(),pane==Some("worktrees"),Action::Chat("worktrees".into())),
            (format!("Inbox     {pending} pending"),pane.is_none()&&state.inbox,Action::Inbox),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 100 + i as i32 * 39 + if i>=3 {29}else{0};
            if active {
                c.rect(14, y, 194, 40, 0x3b3626, 16);
            }
            c.text(
                30,
                y + 9,
                166,
                15,
                if active { MINT } else { WHITE },
                true,
                &label,
            );
            hit(state, 14, y, 194, 40, action);
        }
        c.text(28,221,180,12,DIM,true,"WORKSPACE");
        c.text(30,374,166,15,if state.report_busy.is_some(){GOLD}else{WHITE},true,&state.report_busy.map(|t|format!("{}…",t.split(" · ").last().unwrap_or(t))).unwrap_or_else(||"Cleanup preview".into()));
        if state.report_busy.is_none(){hit(state,14,365,194,36,Action::CleanupPreview);}
        c.text(28,406,178,12,DIM,true,"PROJECT FILTER");
        c.text(30,429,166,15,if scope.is_none(){MINT}else{WHITE},true,"All projects");
        hit(state,14,422,194,36,Action::Select(None));

        for (i, p) in state.data.projects.iter().enumerate() {
            let y=459+i as i32*35;
            if y > height - 115 {
                break;
            }
            let active = state.selected.as_ref() == Some(&p.path);
            if active {
                c.rect(14, y, 194, 38, 0x3b3626, 14);
            }
            c.rect(29, y + 16, 8, 8, [MINT, LILAC, GOLD][i % 3], 8);
            c.text(
                49,
                y + 8,
                122,
                15,
                WHITE,
                active,
                p.path.rsplit(['/', '\\']).next().unwrap_or(""),
            );
            c.text(175, y + 9, 37, 14, DIM, false, &p.trees.len().to_string());
            state.buttons.push((
                RECT {
                    left: 14,
                    top: y,
                    right: 208,
                    bottom: y + 38,
                },
                Action::Select(Some(p.path.clone())),
            ));
        }
        c.text(28, height - 54, 175, 15, MINT, true, "+   Edit projects");
        hit(state, 16, height - 65, 190, 42, Action::Edit);
        if state.chat.is_some(){
            BitBlt(screen,0,0,222,height,dc,0,0,SRCCOPY);
            SelectObject(dc,old);
            DeleteObject(bitmap);
            DeleteDC(dc);
            EndPaint(hwnd,&ps);
            return;
        }
        let x = 254;
        let w = width - x - 32;
        c.text(x, 25, w - 150, 12, DIM, true, &format!("PROJECT  /  {}",scope.as_deref().and_then(|s|s.rsplit('/').next()).unwrap_or("All projects")));
        let title = if state.editing {
            if state.correction.is_some(){"Edit item links"}else if state.retry.is_some(){"Retry failed checks"}else if state.new_item.is_some(){"New work item"}else if state.instruction_item.is_some() { "Send instruction" } else if state.answer_question.is_some() { "Answer agent" } else { "Edit projects" }
        } else if state.recent {"Recent sessions"} else if state.inbox {"Inbox"} else if state.worktrees {"Worktrees"} else {"Work board"};

        c.text(x, 46, w - 140, 31, WHITE, true, title);
        if state.editing {
            c.text(
            x,
            108,
            w,
            16,
            DIM,
            false,
            if state.correction.is_some(){"One line: depends ID, parent ID, include URL, exclude URL, reset URL, done or reopen."}else if state.retry.is_some(){"Enter the numeric GitHub run ID. Only a registered test workflow at the current SHA is eligible."}else if state.new_item.is_some(){"Line 1: title. Line 2: workstream. Remaining lines: objective and acceptance checks."}else if state.instruction_item.is_some() {"First line: session ID. Remaining lines: instruction. Provider permissions still apply."} else if state.answer_question.is_some() {"Type a response to the agent. This is not permission to execute a provider operation."} else {"One full repository path per line. Removing a path only removes it from this list."},
        );
            c.rect(x, height - 74, 138, 40, MINT, 14);
            c.text(x + 17, height - 65, 120, 15, BG, true, if state.correction.is_some(){"Apply"}else if state.retry.is_some(){"Preflight"}else if state.new_item.is_some(){"Create item"}else if state.instruction_item.is_some() {"Queue message"} else if state.answer_question.is_some() {"Send answer"} else {"Save projects"});
            hit(state, x, height - 74, 138, 40, Action::Save);
            c.text(x + 164, height - 65, 100, 15, WHITE, true, "Cancel");
            hit(state, x + 150, height - 74, 110, 40, Action::Cancel);
        } else {
            c.rect(width - 155, 38, 123, 40, MINT, 16);
            c.text(
                width - 133,
                47,
                98,
                15,
                BG,
                true,
                if state.busy && !state.recent || state.loading_history && state.recent {
                    "Scanning…"
                } else {
                    "↻   Refresh"
                },
            );
            hit(state, width - 155, 38, 123, 40, Action::Refresh);
            if !state.recent && !state.inbox && !state.worktrees && !state.busy{
                if let Some(path)=scope.clone(){
                    c.text(width-278,49,111,15,MINT,true,"Actions  ▾");
                    hit(state,width-287,38,122,40,Action::NewItem(path));
                }
            }
            let projects: Vec<_> = state
                .data
                .projects
                .iter()
                .filter(|p| state.selected.as_ref().is_none_or(|s| *s == p.path))
                .collect();
            let count = projects.iter().map(|p| p.trees.len()).sum::<usize>();
            let modified = projects
                .iter()
                .flat_map(|p| &p.trees)
                .filter(|t| t["status"] == "Modified")
                .count();
            let behind = projects
                .iter()
                .flat_map(|p| &p.trees)
                .filter(|t| t["behind"].as_u64().unwrap_or(0) > 0)
                .count();
            let items: Vec<_> = state.board.items.iter()
                .filter(|i| state.selected.as_ref().is_none_or(|p| p == &i.project)).collect();
            let history:Vec<_>=state.history.iter().filter(|r|r.in_scope(&state.data,scope.as_deref())).collect();
            let metrics=if state.recent {recent::APPS.map(|app|(app,history.iter().filter(|r|r.app==app).count(),MINT))}else if state.inbox {
                [("Pending", pending, GOLD), ("Requests", inbox.len(), MINT),
                 ("Completed", state.requests.iter().filter(|r|inbox.contains(&r.id)&&r.state=="completed").count(), LILAC)]
            } else if state.worktrees {
                [("Worktrees", count, MINT), ("Modified", modified, GOLD), ("Behind upstream", behind, LILAC)]
            } else {
                [("Observed work", items.len(), MINT),
                 ("Blocked", items.iter().filter(|i| i.stage=="Blocked"||!i.evidence.blockers.is_empty()).count(), GOLD),
                 ("Stale / partial", items.iter().filter(|i| i.stale).count(), LILAC)]
            };
            let card = (w - 28) / 3;
            for (i, (label, n, color)) in metrics
            .into_iter()
            .enumerate()
            {
                let left = x + (card + 14) * i as i32;
                let active=state.recent && state.provider==Some(i);
                c.rect(left, 105, card, 88, if active {0x3b3626}else{PANEL}, 22);
                if state.recent {
                    state.buttons.push((RECT{left,top:105,right:left+card,bottom:193},Action::Provider(i)));
                    c.text(left+card-84,156,70,13,if active{MINT}else{DIM},true,if active{"Show all"}else{"Filter"});
                }
                c.text(left + 18, 117, card - 32, 14, DIM, true, label);
                c.text(left + 18, 139, card - 32, 30, color, true, &n.to_string());
                c.rect(left + card - 28, 123, 9, 9, color, 9);
            }
            if state.recent {
                c.text(x,217,w-180,15,DIM,false,"Last update · open tabs unknown · refreshes every 30s");
                c.text(x+w-168,217,168,15,MINT,true,"Fdera agents & locks");
                state.buttons.push((RECT{left:x+w-175,top:205,right:x+w,bottom:247},Action::Coordination));
            } else if !state.inbox && state.worktrees {
                for (i, label) in ["All", "Modified"].iter().enumerate() {
                    let left = x + i as i32 * 62;
                    let active = state.dirty == (i == 1);
                    c.text(
                        left,
                        217,
                        95,
                        15,
                        if active { MINT } else { DIM },
                        true,
                        label,
                    );
                    if active {
                        c.rect(left, 245, if i == 0 { 28 } else { 65 }, 3, MINT, 3);
                    }
                    state.buttons.push((
                        RECT {
                            left,
                            top: 206,
                            right: left + if i == 0 { 55 } else { 95 },
                            bottom: 248,
                        },
                        Action::Filter(i == 1),
                    ));
                }
            } else {
                c.text(x, 217, w - 295, 16, WHITE, true, if state.inbox {"Requests and handoffs"} else {"Work items · select a row for details"});
                if !state.inbox && !state.busy && state.report_busy.is_none() {
                    if let Some(path) = state.selected.clone() {
                        c.rect(x + w - 140, 208, 140, 37, PANEL, 12);
                        c.text(x + w - 125, 216, 120, 15, MINT, true, "Plan deploy");
                        state.buttons.push((RECT {left:x+w-140,top:208,right:x+w,bottom:245}, Action::ReleasePlan(path.clone())));
                        c.rect(x+w-286,208,140,37,PANEL,12);
                        c.text(x+w-273,216,125,15,MINT,true,"Release status");
                        state.buttons.push((RECT {left:x+w-286,top:208,right:x+w-146,bottom:245},Action::ReleaseEvidence(path)));
                    }
                }
            }
            let top = 260;
            let row = 64;
            let visible = ((height - top - 57) / row).max(1);
            let mut entries = Vec::new();
            for error in &state.data.errors { if state.recent || scope.as_ref().is_some_and(|s|!error.starts_with(s)){continue}
                entries.push((
                    error.clone(),
                    "Scan issue".into(),
                    String::new(),
                    "Error".into(),
                    GOLD,
                    Action::Details(error.clone()),
                ));
            }
            if state.recent {
                for issue in &state.issues {entries.push((issue.clone(),"Local metadata".into(),String::new(),"Unavailable".into(),GOLD,Action::Details(issue.clone())));}
                for r in history{
                    if state.provider.is_some_and(|i|recent::APPS[i]!=r.app){continue}
                    let path=if r.app==recent::APPS[1]{
                        state.data.projects.iter().flat_map(|g|g.trees.iter()).filter_map(|t|t["worktree"].as_str()).find(|p|r.paths.iter().any(|s|s.replace('/',"-").eq_ignore_ascii_case(&p.replace(['/','.'],"-")))).map(str::to_owned).unwrap_or_else(||format!("Project key · {}",r.paths.join(", ")))
                    }else{r.paths.join(", ")};
                    let title=if r.title.is_empty(){r.id.clone()}else{r.title.split_whitespace().collect::<Vec<_>>().join(" ")};
                    let age=recent::age(r.time);
                    let path=format!("{}  ·  {path}",r.signal);
                    let detail=format!("{}:{}",if r.app==recent::APPS[1]{"claude"}else if r.app==recent::APPS[2]{"codex"}else{"antigravity"},r.id);
                    entries.push((title,path,age,r.app.into(),if r.app==recent::APPS[0]{MINT}else if r.app==recent::APPS[1]{GOLD}else{LILAC},Action::Chat(detail)));
                }
            } else if !state.inbox && !state.worktrees {
                for error in &state.board.errors { if scope.as_ref().is_some_and(|s|!error.starts_with(s)){continue}
                    entries.push((error.clone(), "Workboard source".into(), String::new(), "Partial".into(), GOLD, Action::Details(error.clone())));
                }
                for i in items {
                    let project = i.project.rsplit(['/', '\\']).next().unwrap_or(&i.project);
                    entries.push((i.title.clone(), format!("{} / {} · {}",i.evidence.group.as_deref().unwrap_or(project),i.workstream,i.evidence.participants.first().unwrap_or(&i.next_action)), if i.evidence.pending>0{format!("{} pending",i.evidence.pending)}else if !i.evidence.participants.is_empty(){format!("{} assigned",i.evidence.participants.len())}else if i.observed_agents.is_empty(){"Unknown".into()}else{format!("{} observed",i.observed_agents.len())}, if !i.evidence.blockers.is_empty(){"Blocked".into()}else{i.stage.clone()}, if !i.evidence.blockers.is_empty()||i.stale || i.stage=="Blocked" {GOLD} else {LILAC}, Action::WorkItem(i.id)));
                }
            } else if state.inbox {
                for r in &state.requests { if !inbox.contains(&r.id){continue}
                    entries.push((
                        r.title.clone(),
                        format!(
                            "{} · {} → {}",
                            r.repo.rsplit(['/', '\\']).next().unwrap_or(&r.repo),
                            r.sender.as_deref().unwrap_or(&r.kind),
                            r.target.as_deref().unwrap_or("Human")
                        ),
                        format!("#{}", r.id),
                        if r.deferred{"Deferred".into()}else{r.state.clone()},
                        LILAC,
                        Action::Review(r.id),
                    ));
                }
            } else {
                for project in projects {
                    for tree in &project.trees {
                        if state.dirty && tree["status"] != "Modified" {
                            continue;
                        }
                        let path = tree["worktree"].as_str().unwrap_or("");
                        let branch = tree["branch"]
                            .as_str()
                            .unwrap_or("Detached")
                            .trim_start_matches("refs/heads/");
                        let status = if tree.get("prunable").is_some() {
                            "Prunable"
                        } else {
                            tree["status"].as_str().unwrap_or("Unavailable")
                        };
                        let badge = if status == "Modified" {
                            format!("Modified  {}", tree["changes"])
                        } else {
                            status.into()
                        };
                        let tracking = match (tree["ahead"].as_u64(), tree["behind"].as_u64()) {
                            (Some(a), Some(b)) => format!("↑ {a}    ↓ {b}"),
                            _ => "—".into(),
                        };
                        let sha = tree["HEAD"].as_str().unwrap_or("");
                        let label = format!(
                            "{}{}",
                            branch,
                            if tree.get("locked").is_some() {
                                "  ·  Locked"
                            } else {
                                ""
                            }
                        );
                        let detail = format!(
                            "{label}
{path}

{sha}
{}
{tracking}   {badge}",
                            tree["upstream"].as_str().unwrap_or("No upstream")
                        );
                        entries.push((
                            label,
                            path.into(),
                            tracking,
                            badge,
                            if status == "Clean" { MINT } else { GOLD },
                            Action::Details(detail),
                        ));
                    }
                }
            }
            state.limit = (entries.len() as i32 - visible).max(0);
            state.scroll = state.scroll.clamp(0, state.limit);
            if entries.is_empty() {
                c.text(
                    x,
                    top + 15,
                    w,
                    17,
                    DIM,
                    false,
                    if state.recent && state.loading_history {"Reading provider indexes…"} else if state.recent {"No local sessions found for this selection."} else if state.busy {
                        "Reading repositories…"
                    } else if state.inbox {
                        "Your inbox is empty."
                    } else if !state.worktrees {
                        "No observed work. Add projects or refresh; missing evidence is not completion."
                    } else if state.dirty {
                        "No modified worktrees."
                    } else {
                        "Add a repository using Edit projects."
                    },
                );
            }
            let total = entries.len();
            for (i, (name, path, sync, status, color, action)) in entries
                .into_iter()
                .skip(state.scroll as usize)
                .take(visible as usize)
                .enumerate()
            {
                let y = top + i as i32 * row;
                c.rect(x, y, w, row - 1, SIDE, 0);
                c.rect(x + 1, y + 17, 3, 29, color, 4);
                c.text(x + 18, y + 8, w - 265, 16, WHITE, true, &name);
                c.text(x + 18, y + 32, w - 230, 13, DIM, false, &path);
                c.text(x + w - 226, y + 20, 95, 15, DIM, false, &sync);
                c.rect(x + w - 125, y + 16, 111, 30, PANEL, 24);
                c.text(x + w - 112, y + 21, 96, 14, color, true, &status);
                hit(state, x, y, w, row, action);
            }
            c.text(
                x,
                height - 39,
                w - 200,
                14,
                DIM,
                false,
                &format!(
                    "{}–{} of {}",
                    if total == 0 { 0 } else { state.scroll + 1 },
                    (state.scroll + visible).min(total as i32),
                    total
                ),
            );
            for (offset, label, step) in [(175, "Previous", -visible), (80, "Next", visible)] {
                c.text(width - offset, height - 40, 85, 14, WHITE, true, label);
                hit(
                    state,
                    width - offset,
                    height - 50,
                    80,
                    40,
                    Action::Scroll(step),
                );
            }
        }
        BitBlt(screen, 0, 0, width, height, dc, 0, 0, SRCCOPY);
        SelectObject(dc, old);
        DeleteObject(bitmap);
        DeleteDC(dc);
        EndPaint(hwnd, &ps);
    }
    unsafe fn menu(hwnd:HWND,labels:&[&str])->usize{
        let m=CreatePopupMenu();
        if m.is_null(){return 0;}
        for (i,label) in labels.iter().enumerate(){AppendMenuW(m,MF_STRING,i+1,wide(label).as_ptr());}
        let mut point=POINT{x:0,y:0};GetCursorPos(&mut point);
        let choice=TrackPopupMenu(m,TPM_RETURNCMD|TPM_NONOTIFY,point.x,point.y,0,hwnd,null_mut());
        DestroyMenu(m);choice as usize
    }
    unsafe fn perform(hwnd: HWND, action: Action) {
        let editor = GetDlgItem(hwnd, 1);
        if matches!(action,Action::Board|Action::Inbox|Action::Edit|Action::Recent){
            if STATE.with(|s|s.borrow_mut().chat.take().is_some()){ panel::hide(); }
        }
        if let Action::Select(ref path)=action{
            let pane=STATE.with(|s|{let mut s=s.borrow_mut();s.selected=path.clone();s.chat.clone()});
            if let Some(key)=pane{return perform(hwnd,Action::Chat(key))}
        }
        match action {
            Action::Refresh => refresh(hwnd),
            Action::NewItem(path)=>{
                match menu(hwnd,&["New work item","Run registered tests…","Retry failed validation…","Resources and conflicts","Release status","Plan deployment…"]){
                    1=>{},
                    2=>{report(hwnd,"Fdera · Validation preflight",move||fdera_core::checks::prepare(std::path::Path::new(&path),None).map(|n|format!("Open Inbox request #{n} to review. No workflow started.")).unwrap_or_else(|e|e.to_string()));return;},
                    3=>{STATE.with(|s|{let mut s=s.borrow_mut();s.editing=true;s.retry=Some(path);});SetWindowTextW(editor,wide("").as_ptr());ShowWindow(editor,SW_SHOW);InvalidateRect(hwnd,null(),0);return;},
                    4=>{report(hwnd,"Fdera · Resource report",move||fdera_core::resources::report(Some(&path)));return;},
                    5=>{perform(hwnd,Action::ReleaseEvidence(path));return;},
                    6=>{perform(hwnd,Action::ReleasePlan(path));return;},
                    _=>return,
                }
                STATE.with(|s|{let mut s=s.borrow_mut();s.editing=true;s.new_item=Some(path);s.instruction_item=None;s.answer_question=None;});
                SetWindowTextW(editor,wide("").as_ptr());ShowWindow(editor,SW_SHOW);
            }
            Action::Recent => {
                STATE.with(|s|{let mut s=s.borrow_mut();s.recent=true;s.provider=None;s.inbox=false;s.worktrees=false;s.scroll=0;});
                history(hwnd);
            }
            Action::Coordination => {
                let scope=STATE.with(|s|s.borrow().selected.clone());
                report(hwnd,"Fdera · Resources",move||fdera_core::resources::report(scope.as_deref()));
            }
            Action::ReleaseEvidence(path) => {
                report(hwnd,"Fdera · Release evidence",move || release::inspect(std::path::Path::new(&path)).map(|r|r.summary()).unwrap_or_else(|e|format!("Release evidence unavailable: {e}")));
            }
            Action::CleanupPreview => {
                let paths=STATE.with(|s|s.borrow().selected.clone()).map(|p|vec![p]).unwrap_or_else(saved);
                report(hwnd,"Fdera · Cleanup preview",move || release::cleanup(&paths).summary());
            }
            Action::Chat(key) => {
                let scope=STATE.with(|s|{
                    let s=s.borrow();
                    let mut paths=Vec::new();
                    if let Some(root)=&s.selected{
                        paths.push(root.clone());
                        paths.extend(s.data.projects.iter().filter(|g|&g.path==root).flat_map(|g|g.trees.iter()).filter_map(|t|t["worktree"].as_str().map(str::to_owned)));
                    }
                    paths
                });
                let trees=key=="worktrees";
                match panel::show(hwnd,&key,scope){
                    Ok(())=>{
                        STATE.with(|s|{let mut s=s.borrow_mut();s.chat=Some(key);s.recent=false;push_worktrees(&s);});
                        panel::post(serde_json::json!(["projects", saved()]));
                        if trees{refresh(hwnd);}
                    }
                    Err(e)=>{
                        notify(hwnd,"Conversation pane unavailable",&e.to_string());
                        if trees{STATE.with(|s|{let mut s=s.borrow_mut();s.worktrees=true;s.inbox=false;s.recent=false;});}
                        else{perform(hwnd,Action::Recent);}
                    }
                }
            }
            Action::Details(detail) => {
                if panel::report(hwnd,"Details",&detail).is_ok(){
                    STATE.with(|s|s.borrow_mut().chat=Some("report".into()));
                }else{
                    notify(hwnd,"Details",&detail);
                }
            }
            Action::ReleasePlan(path) => {
                let choice=choose(hwnd,"Plan a deployment",&format!("{path}\n\nNothing is deployed in this step."),&["Prepare a deployment request\nFor a configured Test or Staging environment. You review it in Inbox.","Ask an agent for a release plan\nRead-only assessment. No deployment, merge or migration."],false);
                if choice==1 {
                    let env=choose(hwnd,"Which environment?","A reviewed local deployment policy is required.",&["Staging","Test"],false);
                    if env==1||env==2 {
                        let environment=if env==1 {"staging"}else{"test"};
                        report(hwnd,"Fdera · Deployment preflight",move || {
                            policy::prepare(std::path::Path::new(&path),environment)
                                .map(|id|format!("Request #{id} prepared. Open Inbox to review the exact SHA, workflow and policy. Approval alone does not dispatch."))
                                .unwrap_or_else(|e|format!("Deployment request blocked: {e}"))
                        });
                    }
                    return;
                }
                if choice!=2{return;}
                let choice=choose(hwnd,"Release plan for which environment?",&format!("{path}\n\nRead-only preflight. No deployment, merge or migration will be executed."),&["Staging","Production"],false);
                if choice == 1 || choice == 2 {
                    let environment=if choice==1 {"staging"} else {"production"};
                    let recipient=choose(hwnd,&format!("Who should prepare the {environment} assessment?"),"The request waits in Inbox for your approval.",&["Claude","Codex"],false);
                    if recipient==1 || recipient==2 {
                        let target=if recipient==1 {"claude"} else {"codex"};
                        match workboard::request_release_plan(&path,environment,target) {
                            Ok(id)=>notify(hwnd,&format!("Release assessment #{id} queued"),"Approve it in Inbox. This is planning only, not a deployment."),
                            Err(e)=>notify(hwnd,"Release assessment not queued",&e.to_string()),
                        };
                        refresh(hwnd);
                    }
                }
            }
            Action::WorkItem(id) => {
                let item = STATE.with(|cell| cell.borrow().board.items.iter().find(|i| i.id == id).cloned());
                if let Some(i) = item {
                    let option=menu(hwnd,&["Details and actions","Manage dependencies and links…"]);
                    if option==0{return;}
                    if option==2{
                        STATE.with(|s|{let mut s=s.borrow_mut();s.editing=true;s.correction=Some(id);});
                        SetWindowTextW(editor,wide("").as_ptr());ShowWindow(editor,SW_SHOW);InvalidateRect(hwnd,null(),0);return;
                    }
                    let artifacts = i.artifacts.iter().map(|a| format!("{} #{}: {} [{}]\n{}\n{}\n{}",a.kind,a.number,a.title,a.state,a.url,a.revision,a.checks.iter().take(6).cloned().collect::<Vec<_>>().join("\n"))).collect::<Vec<_>>().join("\n");
                    let agents = if i.observed_agents.is_empty() { "Unknown / no checkout evidence".into() } else { i.observed_agents.join("\n") };
                    let assignments=coordination::assignments(id).map(|v|if v.is_empty() {"None declared".into()} else {v.join("\n")}).unwrap_or_else(|e|format!("Unavailable: {e}"));
                    let activity=coordination::activity(id).map(|v|if v.is_empty() {"No reported activity".into()} else {v.join("\n")}).unwrap_or_else(|e|format!("Unavailable: {e}"));
                    let details = format!("{}\n{} / {}\nStatus: {}\nNext: {}\n\nArtifacts:\n{}\n\nWorktrees:\n{}\n\nObserved agents (not assignments):\n{}\n\nDeclared assignments:\n{}\n\nRecent activity:\n{}",i.title,i.project,i.workstream,i.stage,i.next_action,artifacts,i.worktrees.join("\n"),agents,assignments,activity);
                    let history=coordination::command_history(id).map(|v|if v.is_empty() {"None".into()} else {v.join("\n")}).unwrap_or_else(|e|format!("Unavailable: {e}"));
                    let e=&i.evidence;
                    let details=format!("Item #{id} · {}\nObjective: {}\nDependencies: {}\nBlockers: {}\nPending decisions: {}\n{}\n\nRecent evidence (reported, unverified):\n{}",e.group.as_deref().unwrap_or(&i.project),if e.objective.is_empty(){&i.title}else{&e.objective},e.dependencies.join(", "),e.blockers.join(", "),e.pending,details,e.timeline.join("\n"));
                    let details=format!("{details}\n\nRecent instructions:\n{}",history.chars().take(3500).collect::<String>());
                    let unavailable=i.stale||STATE.with(|s|s.borrow().busy);
                    let choice = if unavailable {
                        notify(hwnd,&i.title,&format!("{details}\n\nRefresh or review stale evidence before sending commands."));0
                    } else {
                        choose(hwnd,&i.title,&details,&["Ask an agent to do something…\nReview, plan, test, CI retry or rollback","Send an instruction…\nTo a session already assigned to this item"],false)
                    };
                    if !unavailable && choice == 2 {
                        match coordination::recipients(id) {
                            Ok(recipients) if !recipients.is_empty()=>{
                                let options=recipients.iter().map(|r|format!("{} · {} · {}{}",r.id,r.label,r.role,if r.stale {" (heartbeat stale)"} else {""})).collect::<Vec<_>>().join("\n");
                                let message=format!("{options}\n\nIn the editor, put the session ID on the first line and the instruction below it. Messages are polled, not injected into the provider.");
                                if confirm(hwnd,"Assigned sessions",&message,"Write instruction",false) {
                                    STATE.with(|s|{let mut s=s.borrow_mut();s.editing=true;s.instruction_item=Some(id);s.answer_question=None;});
                                    let initial=if recipients.len()==1 {format!("{}\r\n",recipients[0].id)} else {String::new()};
                                    SetWindowTextW(editor,wide(&initial).as_ptr());ShowWindow(editor,SW_SHOW);
                                }
                            }
                            Ok(_)=>notify(hwnd,"No assigned sessions","No cooperative sessions are assigned to this work item."),
                            Err(e)=>notify(hwnd,"Sessions unavailable",&e.to_string()),
                        }
                    } else if !unavailable && choice==1 {
                        let intent=match menu(hwnd,&["Review","Delegate planning","Plan tests","Assess CI retry","Propose rollback"]){1=>"review",2=>"delegate",3=>"tests",4=>"retry_ci",5=>"rollback",_=>return};
                        let target=match menu(hwnd,&["Claude","Codex","Antigravity","ChatGPT"]){1=>"claude",2=>"codex",3=>"antigravity",4=>"chatgpt",_=>return};
                        match workboard::request_task(id,target,intent) {
                            Ok(n)=>notify(hwnd,&format!("Request #{n} queued"),"Approve it in Inbox. The recipient picks it up when it polls."),
                            Err(e)=>notify(hwnd,"Request not queued",&e.to_string()),
                        };
                        refresh(hwnd);
                    }
                }
            }
            Action::Review(id) => {
                if STATE.with(|cell|cell.borrow().requests.iter().any(|r|r.id==id&&r.kind=="validation"&&matches!(r.state.as_str(),"dispatching"|"submitted"|"running"|"unknown"))){
                    report(hwnd,"Fdera · Validation result",move||fdera_core::checks::reconcile(id).unwrap_or_else(|e|e.to_string()));return;
                }
                if STATE.with(|cell|cell.borrow().requests.iter().any(|r|r.id==id&&r.kind=="validation"&&r.state=="approved")){
                    match fdera_core::checks::confirmation(id){
                        Ok((message,sha))=>{
                            if confirm(hwnd,"Run validation?",&message,"Run validation",true) {
                                report(hwnd,"Fdera · Validation dispatch",move||fdera_core::checks::dispatch(id,&sha).unwrap_or_else(|e|e.to_string()));
                            }
                        }
                        Err(e)=>notify(hwnd,"Validation unavailable",&e.to_string()),
                    }
                    return;
                }
                let deployment=STATE.with(|cell|cell.borrow().requests.iter().any(|r|r.id==id&&r.kind=="deployment"));
                if deployment {
                    match policy::status(id) {
                        Ok(d) if d.approval_state=="approved"&&d.dispatch_state=="not_dispatched"=>{
                            let message=format!("Request #{}\nRepository: {}\nEnvironment: {}\nBranch: {}\nCommit: {}\n\nOnly continue if you have reviewed migrations and dependencies for this exact commit. Checks, policy and commit are revalidated first. This triggers a real GitHub workflow.",d.request_id,d.repo,d.environment,d.branch,d.candidate_sha);
                            if confirm(hwnd,&format!("Deploy to {}?",d.environment),&message,"Dispatch workflow",true) {
                                report(hwnd,"Fdera · Workflow dispatch",move || {
                                    policy::dispatch(id,&d.candidate_sha,true).and_then(|v|Ok(serde_json::to_string_pretty(&v)?))
                                        .unwrap_or_else(|e|format!("Dispatch blocked or outcome unknown: {e}"))
                                });
                            }
                            return;
                        }
                        Ok(d) if matches!(d.dispatch_state.as_str(),"dispatching"|"submitted"|"unknown")=>{
                            report(hwnd,"Fdera · Workflow reconciliation",move || {
                                policy::reconcile(id).and_then(|v|Ok(serde_json::to_string_pretty(&v)?))
                                    .unwrap_or_else(|e|format!("Reconciliation unavailable: {e}"))
                            });
                            return;
                        }
                        Err(e)=>{notify(hwnd,"Deployment unavailable",&e.to_string());return;}
                        _=>{}
                    }
                }
                let question = STATE.with(|cell| {
                    let state = cell.borrow();
                    state.requests.iter().find(|r| r.id == id).map(|r| {
                        (
                            r.state == "pending",
                            r.kind == "session_question",
                            format!(
                                "{}   →   {}\n{}\n{}\n\n{}\n\n{}",
                                r.sender.as_deref().unwrap_or(&r.kind),
                                r.target.as_deref().unwrap_or("Human"),
                                r.repo,
                                r.title,
                                r.body,
                                r.result.as_deref().unwrap_or("")
                            ),
                        )
                    })
                });
                if let Some((pending, is_question, mut message)) = question {
                    let kind=STATE.with(|s|s.borrow().requests.iter().find(|r|r.id==id).map(|r|r.kind.clone()).unwrap_or_default());
                    let risk=match kind.as_str(){"validation"=>"Validation · requires explicit dispatch","deployment"=>"Deployment · explicit dispatch required","delegation"=>"New provider process · requires separate launch","handoff"=>"Agent handoff · delivery requires polling","session_question"=>"Answer · delivery requires acknowledgment",_=>"Human decision · inspect the request before approval"};
                    message=format!("Request #{id} · {risk}\n{message}\n\nHistory (UTC)\n{}",queue::audit(id).unwrap_or_else(|_|"Unavailable".into()));
                    if pending && !matches!(kind.as_str(),"deployment"|"validation"){
                        let choices=if is_question{vec!["View question and decide","Defer for one hour","Request clarification…"]}else{vec!["View request and decide","Defer for one hour"]};
                        match menu(hwnd,&choices){
                            3=>{
                                if confirm(hwnd,"Ask for clarification?",&format!("{message}\n\nThe originating session is asked to resubmit with scope, risks, options and a recommendation. This closes the question without approval."),"Request clarification",false){
                                    if let Err(e)=coordination::clarify(id){notify(hwnd,"Clarification not sent",&e.to_string());}
                                    refresh(hwnd);
                                } return;
                            }
                            1=>{},2=>{if let Err(e)=queue::defer(id){notify(hwnd,"Could not defer",&e.to_string());}refresh(hwnd);return;},_=>return
                        }
                    }
                    if is_question {
                        match coordination::context(id) {
                            Ok(Some(context))=>message.push_str(&format!("\n\nContext: {context}")),
                            Ok(None)=>message.push_str("\n\nContext unavailable"),
                            Err(e)=>message.push_str(&format!("\n\nContext error: {e}")),
                        }
                    }
                    if pending && is_question {
                        let choice=choose(hwnd,"An agent is asking",&message,&["Write a response…","Reject the question"],false);
                        if choice==1 {
                            STATE.with(|s| {let mut s=s.borrow_mut();s.editing=true;s.answer_question=Some(id);s.instruction_item=None;});
                            SetWindowTextW(editor,wide("").as_ptr());
                            ShowWindow(editor,SW_SHOW);
                        } else if choice==2 {
                            if let Err(e)=queue::decide(id,false) {
                                notify(hwnd,"Could not reject",&e.to_string());
                            }
                            refresh(hwnd);
                        }
                    } else {
                    let choice = if pending {
                        choose(hwnd,"Approve this request?",&message,&["Approve","Reject"],false)
                    } else {
                        notify(hwnd,&format!("Request #{id}"),&message);0
                    };
                    if pending && (choice == 1 || choice == 2) {
                        if let Err(e) = queue::decide(id, choice == 1) {
                            notify(hwnd,"Decision not saved",&e.to_string());
                        }
                        refresh(hwnd);
                    }
                    }
                }
            }
            Action::Edit => {
                if STATE.with(|s| s.borrow().busy) {
                    return;
                }
                STATE.with(|s| {let mut s=s.borrow_mut();s.editing=true;s.answer_question=None;s.instruction_item=None;});
                SetWindowTextW(editor, wide(&saved().join("\r\n")).as_ptr());
                ShowWindow(editor, SW_SHOW);
            }
            Action::Save | Action::Cancel => {
                let correcting=STATE.with(|cell|cell.borrow().correction);
                if let Some(item)=correcting{
                    if matches!(action,Action::Save){
                        let mut buf=vec![0u16;GetWindowTextLengthW(editor) as usize+1];
                        let len=GetWindowTextW(editor,buf.as_mut_ptr(),buf.len() as i32);
                        let value=String::from_utf16_lossy(&buf[..len as usize]);
                        let (op,key)=value.trim().split_once(' ').unwrap_or((value.trim(),""));
                        if let Err(e)=fdera_core::domain::link(item,op,key.trim()){
                            notify(hwnd,"Cannot edit links",&e.to_string());return;
                        }
                        refresh(hwnd);
                    }
                    STATE.with(|s|{let mut s=s.borrow_mut();s.editing=false;s.correction=None;});
                    ShowWindow(editor,SW_HIDE);InvalidateRect(hwnd,null(),0);return;
                }
                let retry=STATE.with(|s|s.borrow().retry.clone());
                if let Some(path)=retry{
                    if matches!(action,Action::Save){
                        let mut buf=vec![0u16;GetWindowTextLengthW(editor) as usize+1];
                        let len=GetWindowTextW(editor,buf.as_mut_ptr(),buf.len() as i32);
                        let Ok(id)=String::from_utf16_lossy(&buf[..len as usize]).trim().parse::<u64>() else{notify(hwnd,"Enter a run ID","Expected the numeric ID of the failed workflow run.");return;};
                        report(hwnd,"Fdera · Retry preflight",move||fdera_core::checks::prepare(std::path::Path::new(&path),Some(id)).map(|n|format!("Review request #{n} in Inbox. No retry started.")).unwrap_or_else(|e|e.to_string()));
                    }
                    STATE.with(|s|{let mut s=s.borrow_mut();s.editing=false;s.retry=None;});
                    ShowWindow(editor,SW_HIDE);InvalidateRect(hwnd,null(),0);return;
                }
                let creating=STATE.with(|s|s.borrow().new_item.clone());
                if let Some(path)=creating{
                    if matches!(action,Action::Save){
                        let mut buf=vec![0u16;GetWindowTextLengthW(editor) as usize+1];
                        let len=GetWindowTextW(editor,buf.as_mut_ptr(),buf.len() as i32);
                        let value=String::from_utf16_lossy(&buf[..len as usize]);
                        let mut lines=value.lines();
                        let title=lines.next().unwrap_or("").trim();
                        let stream=lines.next().unwrap_or("").trim();
                        let objective=lines.collect::<Vec<_>>().join("\n");
                        let key=format!("ui-{}",std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos());
                        if let Err(e)=fdera_core::domain::create(std::path::Path::new(&path),&key,"task",stream,title,&objective){
                            notify(hwnd,"Cannot create item",&e.to_string());return;
                        }
                        refresh(hwnd);
                    }
                    STATE.with(|s|{let mut s=s.borrow_mut();s.new_item=None;s.editing=false;});
                    ShowWindow(editor,SW_HIDE);InvalidateRect(hwnd,null(),0);return;
                }
                let instruction_item=STATE.with(|s|s.borrow().instruction_item);
                if let Some(item)=instruction_item {
                    if matches!(action,Action::Save) {
                        let mut buf=vec![0u16;GetWindowTextLengthW(editor) as usize+1];
                        let len=GetWindowTextW(editor,buf.as_mut_ptr(),buf.len() as i32);
                        let input=String::from_utf16_lossy(&buf[..len as usize]);
                        let Some((first,body))=input.split_once('\n') else {
                            notify(hwnd,"Add the instruction","Put the session ID on the first line and the instruction below it.");return;
                        };
                        let Ok(session)=first.trim().parse::<i64>() else {
                            notify(hwnd,"Invalid session ID","The first line must be the numeric session ID.");return;
                        };
                        let recipient=match coordination::recipients(item) {
                            Ok(rows)=>rows.into_iter().find(|r|r.id==session),
                            Err(e)=>{notify(hwnd,"Sessions unavailable",&e.to_string());return;}
                        };
                        let Some(r)=recipient else {notify(hwnd,"Session no longer assigned","Choose another session.");return;};
                        let question=format!("Queue instruction to {} (session {}){}?\n\n{}\n\nThis is a message, not permission to bypass provider or project safeguards.",r.label,r.id,if r.stale {" · heartbeat stale"} else {""},body.trim());
                        if !confirm(hwnd,&format!("Send to {}?",r.label),&question,"Queue instruction",false){return;}
                        match coordination::send_instruction(item,session,body.trim()){
                            Ok(id)=>notify(hwnd,&format!("Instruction #{id} queued"),"The session picks it up when it next polls."),
                            Err(e)=>{notify(hwnd,"Instruction not queued",&e.to_string());return;}
                        }
                    }
                    ShowWindow(editor,SW_HIDE);
                    STATE.with(|s|{let mut s=s.borrow_mut();s.editing=false;s.instruction_item=None;});
                    InvalidateRect(hwnd,null(),0);return;
                }
                let answer_id=STATE.with(|s| s.borrow().answer_question);
                if let Some(id)=answer_id {
                    if matches!(action,Action::Save) {
                        let mut buf=vec![0u16; GetWindowTextLengthW(editor) as usize + 1];
                        let len=GetWindowTextW(editor,buf.as_mut_ptr(),buf.len() as i32);
                        let input=String::from_utf16_lossy(&buf[..len as usize]);
                        if let Err(e)=coordination::answer(id,&input) {
                            notify(hwnd,"Answer not sent",&e.to_string());
                            return;
                        }
                        refresh(hwnd);
                    }
                    ShowWindow(editor,SW_HIDE);
                    STATE.with(|s| {let mut s=s.borrow_mut();s.editing=false;s.answer_question=None;});
                    InvalidateRect(hwnd,null(),0);
                    return;
                }
                if matches!(action, Action::Save) {
                    let mut buf = vec![0u16; GetWindowTextLengthW(editor) as usize + 1];
                    let len = GetWindowTextW(editor, buf.as_mut_ptr(), buf.len() as i32);
                    let input = String::from_utf16_lossy(&buf[..len as usize]);
                    let paths: Vec<_> = input
                        .lines()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .collect();
                    if paths.iter().any(|p| !std::path::Path::new(p).is_absolute()) {
                        notify(hwnd,"Check the project paths","Use one absolute path per line.");
                        return;
                    }
                    let tmp = settings().with_extension(format!("{}.tmp", std::process::id()));
                    if let Err(e) = std::fs::write(&tmp, serde_json::to_vec(&paths).unwrap())
                        .and_then(|_| std::fs::rename(tmp, settings()))
                    {
                        notify(hwnd,"Projects not saved",&e.to_string());
                        return;
                    }
                    refresh(hwnd);
                }
                ShowWindow(editor, SW_HIDE);
                STATE.with(|s| s.borrow_mut().editing = false);
            }
            other => STATE.with(|cell| {
                let mut s = cell.borrow_mut();
                match other {
                    Action::Scroll(delta) => {
                        s.scroll = (s.scroll + delta).clamp(0, s.limit);
                        return;
                    }
                    Action::Provider(i)=>s.provider=if s.provider==Some(i){None}else{Some(i)},
                    Action::Select(path) => {
                        s.selected = path;

                        s.dirty = false;
                    }
                    Action::Board => { s.worktrees = false; s.inbox = false; s.recent=false; s.dirty = false; }
                    Action::Filter(dirty) => s.dirty = dirty,
                    Action::Inbox => {
                        s.inbox = true;
                        s.recent=false;s.worktrees=false;
                    }
                    _ => (),
                }
                s.scroll = 0;
            }),
        }
        InvalidateRect(hwnd, null(), 0);
    }
    unsafe extern "system" fn handle(hwnd: HWND, msg: u32, w: usize, l: isize) -> isize {
        match msg {
            panel::BADGE=>{panel::badge(w);InvalidateRect(hwnd,null(),0);}
            panel::EVENT=>panel::event(hwnd),
            panel::CLOSE=>{
                if STATE.with(|s|s.borrow_mut().chat.take().is_some()){panel::hide();}
                InvalidateRect(hwnd,null(),0);
            }
            WM_CLOSE if panel::live()>0=>{
                if confirm(hwnd,"Close Fdera?","Connected agent terminals will close and running turns may be interrupted.","Close Fdera",true){DestroyWindow(hwnd);}
            }
            WM_TIMER if w==77=>{if STATE.with(|s|{let s=s.borrow();s.recent&&!s.editing}){history(hwnd);}}
            WM_CREATE => {
                SetTimer(hwnd,77,30000,None);
                let editor = CreateWindowExW(
                    0,
                    wide("EDIT").as_ptr(),
                    null(),
                    WS_CHILD
                        | WS_BORDER
                        | WS_VSCROLL
                        | ES_MULTILINE as u32
                        | ES_WANTRETURN as u32
                        | ES_AUTOVSCROLL as u32,
                    254,
                    150,
                    650,
                    300,
                    hwnd,
                    1 as _,
                    null_mut(),
                    null(),
                );
                SendMessageW(
                    editor,
                    WM_SETFONT,
                    GetStockObject(DEFAULT_GUI_FONT) as usize,
                    1,
                );
                refresh(hwnd);
            }
            HISTORY_READY=>{
                if let Some((rows,issues))=HISTORY.lock().unwrap().take(){
                    STATE.with(|s|{let mut s=s.borrow_mut();s.loading_history=false;s.history=rows;s.issues=issues;});
                    InvalidateRect(hwnd,null(),0);
                }
            }
            LOCAL_READY=>{
                if let Some((data,requests))=LOCAL.lock().unwrap().take(){
                    STATE.with(|cell|{let mut s=cell.borrow_mut();s.data=data;s.requests=requests;push_worktrees(&s);});
                    InvalidateRect(hwnd,null(),0);
                }
            }
            WM_APP => {
                if let Some((data, board, requests)) = READY.lock().unwrap().take() {
                    STATE.with(|cell| {
                        let mut s = cell.borrow_mut();
                        if !data
                            .projects
                            .iter()
                            .any(|p| Some(&p.path) == s.selected.as_ref())
                        {
                            s.selected = None;
                        }
                        s.data = data;
                        s.board = board;
                        s.requests = requests;
                        s.busy = false;
                        push_worktrees(&s);
                    });
                    InvalidateRect(hwnd, null(), 0);
                }
            }
            REPORT_READY => {
                let result=REPORT.lock().unwrap().take();
                STATE.with(|s|s.borrow_mut().report_busy=None);
                InvalidateRect(hwnd,null(),0);
                if let Some((title,body))=result {
                    let body=body.chars().take(60000).collect::<String>();
                    if panel::report(hwnd,&title,&body).is_ok(){
                        STATE.with(|s|s.borrow_mut().chat=Some("report".into()));
                    }else{
                        notify(hwnd,title.trim_start_matches("Fdera · "),&body.chars().take(12000).collect::<String>());
                    }
                    refresh(hwnd);
                }
            }
            WM_GETMINMAXINFO => {
                (*(l as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: 880, y: 640 };
            }
            WM_SIZE => {
                let width = (l & 65535) as i32;
                let height = ((l >> 16) & 65535) as i32;
                if width > 0 {
                    panel::resize(hwnd);
                    MoveWindow(GetDlgItem(hwnd, 1), 254, 150, width - 286, height - 245, 1);
                }
                InvalidateRect(hwnd, null(), 0);
            }
            WM_ERASEBKGND => return 1,
            WM_PAINT => STATE.with(|cell| paint(hwnd, &mut cell.borrow_mut())),
            WM_MOUSEWHEEL if STATE.with(|s|s.borrow().chat.is_some())=>return 0,
            WM_MOUSEWHEEL => perform(
                hwnd,
                Action::Scroll(if (w >> 16) as i16 > 0 { -3 } else { 3 }),
            ),
            WM_LBUTTONUP => {
                let point = POINT {
                    x: (l & 65535) as i32,
                    y: ((l >> 16) & 65535) as i32,
                };
                let action = STATE.with(|cell| {
                    let s = cell.borrow();
                    s.buttons
                        .iter()
                        .rev()
                        .find(|(r, a)| {
                            (!s.editing || matches!(a, Action::Save | Action::Cancel))
                                && PtInRect(r, point) != 0
                        })
                        .map(|(_, a)| a.clone())
                });
                if let Some(a) = action {
                    perform(hwnd, a)
                }
            }
            WM_DESTROY => {panel::close();PostQuitMessage(0)},
            _ => return DefWindowProcW(hwnd, msg, w, l),
        }
        0
    }
    pub fn run() {
        unsafe {
            let class = wide("FderaDashboard");
            let instance = GetModuleHandleW(null());
            let wc = WNDCLASSW {
                lpfnWndProc: Some(handle),
                hInstance: instance,
                hIcon: LoadIconW(instance, 1 as *const u16),
                lpszClassName: class.as_ptr(),
                hbrBackground: (COLOR_BTNFACE + 1) as _,
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                ..Default::default()
            };
            assert_ne!(RegisterClassW(&wc), 0);
            let window = CreateWindowExW(
                0,
                class.as_ptr(),
                wide("Fdera  |  Workspace").as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE | WS_CLIPCHILDREN,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                1380,
                810,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            assert!(!window.is_null());
            ShowWindow(window, SW_RESTORE);
            SetForegroundWindow(window);
            perform(window,Action::Chat("queue".into()));
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}
