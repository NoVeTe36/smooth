//! Which apps are open, for the island that lists and ends them.
use crate::app::App;
use crate::jobs;
use crate::state::What;
use crate::views::topic;
use smooth_core::config::Island;
use smooth_core::running::{list, update, Sign};
use smooth_core::tasks::{match_app, EXPLORER};
use smooth_platform::{tray, util, wins};

impl App {
    /// Look at the windows and the icons in the notification area once more. Costs nothing while nobody shows the list.
    pub fn running(&mut self) {
        let open = self.panel() == Some(&What::Widget(Island::Running));
        if !open && !self.st.cfg.bar.order.contains(&Island::Running) {
            return;
        }
        let st = &mut self.st;
        let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
        let windows = format!("{}\\", util::windows_dir().to_lowercase());
        let me = std::process::id();
        let mut signs: Vec<Sign> = vec![];
        for w in st.wins.iter().filter(|w| w.pid != me && wins::exists(w.hwnd)) {
            let Some(id) = st.owner.get(&w.hwnd) else { continue };
            // Explorer is also the desktop, and the frame of a Store app belongs to all of them.
            let exe = w.exe.to_lowercase();
            let shared =
                id.eq_ignore_ascii_case(EXPLORER) || wins::is_shell(w.pid) || ["explorer.exe", "applicationframehost.exe"].iter().any(|f| exe.strip_suffix(f).is_some_and(|d| d.starts_with(&windows)));
            signs.push(Sign { id: id.clone(), exe: w.exe.clone(), pid: if shared { 0 } else { w.pid }, window: Some(w.hwnd) });
        }
        self.tray_owners.retain(|h, _| st.tray.iter().any(|i| i.hwnd == *h));
        for i in st.tray.iter().filter(|i| i.available() && wins::exists(i.hwnd)) {
            let (pid, exe) = self.tray_owners.entry(i.hwnd).or_insert_with(|| {
                let pid = tray::owner_pid(i);
                (pid, util::process_path(pid).unwrap_or_default())
            });
            // What comes with Windows is no app, and without a path there is nothing to call it.
            if *pid == me || exe.is_empty() || exe.to_lowercase().starts_with(&windows) {
                continue;
            }
            let id = match_app("", exe, &apps).map_or_else(|| exe.clone(), |i| apps[i].0.to_string());
            signs.push(Sign { id, exe: exe.clone(), pid: *pid, window: None });
        }
        let mut now = list(&signs, &apps);
        for r in &now {
            if r.id.contains(":\\") && !st.apps.iter().any(|a| a.id == r.id) && !st.names.contains_key(&r.id) {
                st.names.insert(r.id.clone(), util::file_stem(&r.id));
                jobs::describe(&self.link, r.id.clone());
            }
        }
        now.sort_by_key(|r| (st.app_name(&r.id).to_lowercase(), r.id.clone()));
        if open {
            now = update(&st.running, now);
        }
        if now != st.running {
            st.running = now;
            self.dirty |= topic::RUNNING;
        }
    }
}
