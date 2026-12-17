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
mod dashboard {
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
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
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
        Worktrees,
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
        Details(String),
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
            MessageBoxW(hwnd,wide(&format!("{active} is still running. No new action started. Try again when it finishes.")).as_ptr(),wide("Fdera").as_ptr(),MB_OK);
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
        for (i, (label, active, action)) in [
            (
                "Work board".to_owned(),
                !state.inbox && !state.worktrees && !state.recent,
                Action::Board,
            ),
            (
                "Worktrees".to_owned(),
                state.worktrees,
                Action::Worktrees,
            ),
            (
                format!("Inbox     {pending} pending"),
                state.inbox,
                Action::Inbox,
            ),
            ("Recent sessions".to_owned(),state.recent,Action::Recent),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 98 + i as i32 * 47;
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
        c.text(30,295,166,15,if state.report_busy.is_some(){GOLD}else{WHITE},true,&state.report_busy.map(|t|format!("{}…",t.split(" · ").last().unwrap_or(t))).unwrap_or_else(||"Cleanup preview".into()));
        if state.report_busy.is_none(){hit(state,14,284,194,40,Action::CleanupPreview);}
        c.text(28,338,178,12,DIM,true,"PROJECT FILTER");
        c.text(30,363,166,15,if scope.is_none(){MINT}else{WHITE},true,"All projects");
        hit(state,14,354,194,36,Action::Select(None));

        for (i, p) in state.data.projects.iter().enumerate() {
            let y=391+i as i32*38;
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
                    let detail=format!("{} · {}\n{}\n\n{}\n{}\n\nLocal history only. This does not confirm an open window or running agent.",r.app,age,title,path,r.id);
                    entries.push((title,path,age,r.app.into(),if r.app==recent::APPS[0]{MINT}else if r.app==recent::APPS[1]{GOLD}else{LILAC},Action::Details(detail)));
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
            Action::Details(detail) => {
                MessageBoxW(hwnd, wide(&detail).as_ptr(), wide("Fdera").as_ptr(), MB_OK);
            }
            Action::ReleasePlan(path) => {
                let choice=MessageBoxW(hwnd,wide("Yes: prepare a configured Test/Staging deployment request. No: ask an agent for a read-only release plan. Cancel: do nothing. No deployment occurs in this step.").as_ptr(),wide("Fdera · Deploy request").as_ptr(),MB_YESNOCANCEL | MB_DEFBUTTON3);
                if choice==IDYES {
                    let env=MessageBoxW(hwnd,wide("Yes: Staging. No: Test. Cancel: do nothing. A reviewed local policy is required.").as_ptr(),wide("Fdera · Environment").as_ptr(),MB_YESNOCANCEL | MB_DEFBUTTON3);
                    if env==IDYES||env==IDNO {
                        let environment=if env==IDYES {"staging"}else{"test"};
                        report(hwnd,"Fdera · Deployment preflight",move || {
                            policy::prepare(std::path::Path::new(&path),environment)
                                .map(|id|format!("Request #{id} prepared. Open Inbox to review the exact SHA, workflow and policy. Approval alone does not dispatch."))
                                .unwrap_or_else(|e|format!("Deployment request blocked: {e}"))
                        });
                    }
                    return;
                }
                if choice!=IDNO{return;}
                let question=format!("Project: {path}\nRequest a READ-ONLY release preflight. No deployment, merge or migration will be executed.\n\nYes: staging. No: production. Cancel: do nothing.");
                let choice=MessageBoxW(hwnd,wide(&question).as_ptr(),wide("Fdera · Plan deploy").as_ptr(),MB_YESNOCANCEL | MB_DEFBUTTON3);
                if choice == IDYES || choice == IDNO {
                    let environment=if choice==IDYES {"staging"} else {"production"};
                    let question=format!("Prepare {environment} release assessment?\nYes: Claude. No: Codex. Cancel: do nothing.");
                    let recipient=MessageBoxW(hwnd,wide(&question).as_ptr(),wide("Fdera · Recipient").as_ptr(),MB_YESNOCANCEL | MB_DEFBUTTON3);
                    if recipient==IDYES || recipient==IDNO {
                        let target=if recipient==IDYES {"claude"} else {"codex"};
                        let message=match workboard::request_release_plan(&path,environment,target) {
                            Ok(id)=>format!("Release assessment #{id} queued. Approve in Inbox. This is planning only, not a deployment."),
                            Err(e)=>e.to_string(),
                        };
                        MessageBoxW(hwnd,wide(&message).as_ptr(),wide("Fdera").as_ptr(),MB_OK);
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
                    let prompt = if unavailable { format!("{details}\n\nRefresh or review stale evidence before sending commands.") } else { format!("{details}\n\nYes: choose an agent task. No: send instruction to an assigned session. Cancel: leave unchanged.") };
                    let choice = MessageBoxW(hwnd,wide(&prompt).as_ptr(),wide("Fdera · Work item").as_ptr(),if unavailable { MB_OK } else { MB_YESNOCANCEL | MB_DEFBUTTON3 });
                    if !unavailable && choice == IDNO {
                        match coordination::recipients(id) {
                            Ok(recipients) if !recipients.is_empty()=>{
                                let options=recipients.iter().map(|r|format!("{} · {} · {}{}",r.id,r.label,r.role,if r.stale {" (heartbeat stale)"} else {""})).collect::<Vec<_>>().join("\n");
                                let message=format!("Choose a recipient ID from this list:\n{options}\n\nEnter the ID on the first line and instruction on subsequent lines. Messages are polled, not injected into the provider.");
                                if MessageBoxW(hwnd,wide(&message).as_ptr(),wide("Fdera · Recipient").as_ptr(),MB_OKCANCEL | MB_DEFBUTTON2)==IDOK {
                                    STATE.with(|s|{let mut s=s.borrow_mut();s.editing=true;s.instruction_item=Some(id);s.answer_question=None;});
                                    let initial=if recipients.len()==1 {format!("{}\r\n",recipients[0].id)} else {String::new()};
                                    SetWindowTextW(editor,wide(&initial).as_ptr());ShowWindow(editor,SW_SHOW);
                                }
                            }
                            Ok(_)=>{MessageBoxW(hwnd,wide("No assigned cooperative sessions for this work item.").as_ptr(),wide("Fdera").as_ptr(),MB_OK);}
                            Err(e)=>{MessageBoxW(hwnd,wide(&e.to_string()).as_ptr(),wide("Fdera").as_ptr(),MB_OK);}
                        }
                    } else if !unavailable && choice==IDYES {
                        let intent=match menu(hwnd,&["Review","Delegate planning","Plan tests","Assess CI retry","Propose rollback"]){1=>"review",2=>"delegate",3=>"tests",4=>"retry_ci",5=>"rollback",_=>return};
                        let target=match menu(hwnd,&["Claude","Codex","Antigravity","ChatGPT"]){1=>"claude",2=>"codex",3=>"antigravity",4=>"chatgpt",_=>return};
                        let message=match workboard::request_task(id,target,intent) {
                            Ok(n)=>format!("{intent} request #{n} queued. Approve it in Inbox; recipient must poll the handoff."),
                            Err(e)=>e.to_string(),
                        };
                        MessageBoxW(hwnd,wide(&message).as_ptr(),wide("Fdera").as_ptr(),MB_OK);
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
                            if MessageBoxW(hwnd,wide(&message).as_ptr(),wide("Fdera · Confirm validation").as_ptr(),MB_OKCANCEL|MB_DEFBUTTON2|MB_ICONWARNING)==IDOK {
                                report(hwnd,"Fdera · Validation dispatch",move||fdera_core::checks::dispatch(id,&sha).unwrap_or_else(|e|e.to_string()));
                            }
                        }
                        Err(e)=>{MessageBoxW(hwnd,wide(&e.to_string()).as_ptr(),wide("Validation unavailable").as_ptr(),MB_OK);}
                    }
                    return;
                }
                let deployment=STATE.with(|cell|cell.borrow().requests.iter().any(|r|r.id==id&&r.kind=="deployment"));
                if deployment {
                    match policy::status(id) {
                        Ok(d) if d.approval_state=="approved"&&d.dispatch_state=="not_dispatched"=>{
                            let message=format!("Request #{}\nRepository: {}\nEnvironment: {}\nBranch: {}\nExact candidate SHA: {}\n\nHave you reviewed migrations and dependencies for this exact commit, and do you authorize dispatch? Checks, policy and SHA will be revalidated. This triggers a real configured GitHub workflow. Cancel leaves it unchanged.",d.request_id,d.repo,d.environment,d.branch,d.candidate_sha);
                            if MessageBoxW(hwnd,wide(&message).as_ptr(),wide("Fdera · Confirm workflow dispatch").as_ptr(),MB_OKCANCEL|MB_DEFBUTTON2|MB_ICONWARNING)==IDOK {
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
                        Err(e)=>{MessageBoxW(hwnd,wide(&e.to_string()).as_ptr(),wide("Fdera · Deployment unavailable").as_ptr(),MB_OK);return;}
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
                                if MessageBoxW(hwnd,wide(&format!("{message}\n\nAsk the originating session to resubmit with scope, risks, options and a recommendation? This closes this question without approval.")).as_ptr(),wide("Clarify").as_ptr(),MB_OKCANCEL|MB_DEFBUTTON2)==IDOK{
                                    if let Err(e)=coordination::clarify(id){MessageBoxW(hwnd,wide(&e.to_string()).as_ptr(),wide("Fdera").as_ptr(),MB_OK);}
                                    refresh(hwnd);
                                } return;
                            }
                            1=>{},2=>{if let Err(e)=queue::defer(id){MessageBoxW(hwnd,wide(&e.to_string()).as_ptr(),wide("Fdera").as_ptr(),MB_OK);}refresh(hwnd);return;},_=>return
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
                        message.push_str("\n\nYes: write a response. No: reject the request. Cancel: leave pending.");
                        let choice=MessageBoxW(hwnd,wide(&message).as_ptr(),wide("Fdera · Agent question").as_ptr(),MB_YESNOCANCEL | MB_DEFBUTTON3);
                        if choice==IDYES {
                            STATE.with(|s| {let mut s=s.borrow_mut();s.editing=true;s.answer_question=Some(id);s.instruction_item=None;});
                            SetWindowTextW(editor,wide("").as_ptr());
                            ShowWindow(editor,SW_SHOW);
                        } else if choice==IDNO {
                            if let Err(e)=queue::decide(id,false) {
                                MessageBoxW(hwnd,wide(&e.to_string()).as_ptr(),wide("Fdera").as_ptr(),MB_OK);
                            }
                            refresh(hwnd);
                        }
                    } else {
                    if pending {
                        message.push_str(
                            "\nApprove this request? No rejects it. Cancel leaves it pending.",
                        );
                    }
                    let choice = MessageBoxW(
                        hwnd,
                        wide(&message).as_ptr(),
                        wide("Fdera  ·  Inbox").as_ptr(),
                        if pending {
                            MB_YESNOCANCEL | MB_DEFBUTTON3
                        } else {
                            MB_OK
                        },
                    );
                    if pending && (choice == IDYES || choice == IDNO) {
                        if let Err(e) = queue::decide(id, choice == IDYES) {
                            MessageBoxW(
                                hwnd,
                                wide(&e.to_string()).as_ptr(),
                                wide("Fdera").as_ptr(),
                                MB_OK,
                            );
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
                            MessageBoxW(hwnd,wide(&e.to_string()).as_ptr(),wide("Cannot edit links").as_ptr(),MB_OK);return;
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
                        let Ok(id)=String::from_utf16_lossy(&buf[..len as usize]).trim().parse::<u64>() else{MessageBoxW(hwnd,wide("Expected a numeric run ID").as_ptr(),wide("Fdera").as_ptr(),MB_OK);return;};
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
                            MessageBoxW(hwnd,wide(&e.to_string()).as_ptr(),wide("Cannot create item").as_ptr(),MB_OK);return;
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
                            MessageBoxW(hwnd,wide("Enter session ID on line one and an instruction below.").as_ptr(),wide("Fdera").as_ptr(),MB_OK);return;
                        };
                        let Ok(session)=first.trim().parse::<i64>() else {
                            MessageBoxW(hwnd,wide("Invalid session ID").as_ptr(),wide("Fdera").as_ptr(),MB_OK);return;
                        };
                        let recipient=match coordination::recipients(item) {
                            Ok(rows)=>rows.into_iter().find(|r|r.id==session),
                            Err(e)=>{MessageBoxW(hwnd,wide(&e.to_string()).as_ptr(),wide("Fdera").as_ptr(),MB_OK);return;}
                        };
                        let Some(r)=recipient else {MessageBoxW(hwnd,wide("Session no longer assigned").as_ptr(),wide("Fdera").as_ptr(),MB_OK);return;};
                        let question=format!("Queue instruction to {} (session {}){}?\n\n{}\n\nThis is a message, not permission to bypass provider or project safeguards.",r.label,r.id,if r.stale {" · heartbeat stale"} else {""},body.trim());
                        if MessageBoxW(hwnd,wide(&question).as_ptr(),wide("Fdera · Confirm recipient").as_ptr(),MB_OKCANCEL | MB_DEFBUTTON2)!=IDOK{return;}
                        match coordination::send_instruction(item,session,body.trim()){
                            Ok(id)=>{MessageBoxW(hwnd,wide(&format!("Instruction #{id} queued. Await recipient polling.")).as_ptr(),wide("Fdera").as_ptr(),MB_OK);}
                            Err(e)=>{MessageBoxW(hwnd,wide(&e.to_string()).as_ptr(),wide("Fdera").as_ptr(),MB_OK);return;}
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
                            MessageBoxW(hwnd,wide(&e.to_string()).as_ptr(),wide("Answer failed").as_ptr(),MB_OK);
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
                        MessageBoxW(
                            hwnd,
                            wide("Use one absolute path per line.").as_ptr(),
                            wide("Fdera").as_ptr(),
                            MB_OK,
                        );
                        return;
                    }
                    let tmp = settings().with_extension(format!("{}.tmp", std::process::id()));
                    if let Err(e) = std::fs::write(&tmp, serde_json::to_vec(&paths).unwrap())
                        .and_then(|_| std::fs::rename(tmp, settings()))
                    {
                        MessageBoxW(
                            hwnd,
                            wide(&e.to_string()).as_ptr(),
                            wide("Save failed").as_ptr(),
                            MB_OK,
                        );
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
                    Action::Worktrees => { s.worktrees = true; s.inbox = false; s.recent=false; s.dirty = false; }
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
                    STATE.with(|cell|{let mut s=cell.borrow_mut();s.data=data;s.requests=requests;});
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
                    });
                    InvalidateRect(hwnd, null(), 0);
                }
            }
            REPORT_READY => {
                let result=REPORT.lock().unwrap().take();
                STATE.with(|s|s.borrow_mut().report_busy=None);
                InvalidateRect(hwnd,null(),0);
                if let Some((title,body))=result {
                    let body=body.chars().take(12000).collect::<String>();
                    MessageBoxW(hwnd,wide(&body).as_ptr(),wide(&title).as_ptr(),MB_OK);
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
                    MoveWindow(GetDlgItem(hwnd, 1), 254, 150, width - 286, height - 245, 1);
                }
                InvalidateRect(hwnd, null(), 0);
            }
            WM_ERASEBKGND => return 1,
            WM_PAINT => STATE.with(|cell| paint(hwnd, &mut cell.borrow_mut())),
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
            WM_DESTROY => PostQuitMessage(0),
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
                1160,
                810,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            assert!(!window.is_null());
            ShowWindow(window, SW_RESTORE);
            SetForegroundWindow(window);
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}
