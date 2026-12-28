//! The apps somebody has open, and which processes go when one of them is ended.
use crate::tasks::match_app;
use std::collections::HashSet;

/// Something on the screen that says an app is running: a window, or an icon in the notification area.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sign {
    /// The app it belongs to.
    pub id: String,
    /// The program behind it; empty if Windows does not tell.
    pub exe: String,
    /// 0: nobody whose end would be the end of this app.
    pub pid: u32,
    /// `None` for an icon.
    pub window: Option<isize>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Running {
    pub id: String,
    /// Front to back. Without any it is only in the notification area.
    pub windows: Vec<isize>,
    /// The processes of its windows and icons, but not their helpers.
    pub pids: Vec<u32>,
    /// It was there when the list was opened. It keeps its place, or the next one would slip under the pointer.
    pub gone: bool,
}
impl Running {
    /// Whether both are the same line of the list. An app that closes to the notification area moves to the other part.
    fn same(&self, o: &Running) -> bool {
        self.id == o.id && self.windows.is_empty() == o.windows.is_empty()
    }
}

/// One line for each app. Those that share a process share a line, because they can only end together:
/// a browser and the web pages that are installed as apps. `apps` are `(id, program behind the shortcut)`.
pub fn list(signs: &[Sign], apps: &[(&str, &str)]) -> Vec<Running> {
    let mut out: Vec<Running> = vec![];
    for s in signs {
        let (mut mine, rest): (Vec<_>, Vec<_>) = out.into_iter().partition(|r| r.id == s.id || s.pid != 0 && r.pids.contains(&s.pid));
        out = rest;
        let mut one = Running { id: s.id.clone(), ..Default::default() };
        if mine.iter().any(|r| r.id != s.id) {
            // The program itself lends its name if it is known, or else whoever came first.
            one.id = match_app("", &s.exe, apps).map_or_else(|| mine[0].id.clone(), |i| apps[i].0.to_string());
        }
        for r in &mut mine {
            one.windows.append(&mut r.windows);
            one.pids.append(&mut r.pids);
        }
        one.windows.extend(s.window);
        if s.pid != 0 && !one.pids.contains(&s.pid) {
            one.pids.push(s.pid);
        }
        out.push(one);
    }
    out
}

/// The list while somebody looks at it: what was there stays where it was, and what is new goes to the end.
pub fn update(old: &[Running], new: Vec<Running>) -> Vec<Running> {
    let mut new: Vec<Option<Running>> = new.into_iter().map(Some).collect();
    let mut out: Vec<Running> = vec![];
    for o in old {
        let now = new.iter_mut().find(|n| n.as_ref().is_some_and(|n| n.same(o))).and_then(Option::take);
        out.push(now.unwrap_or_else(|| Running { gone: true, windows: o.windows.clone(), id: o.id.clone(), pids: vec![] }));
    }
    out.extend(new.into_iter().flatten());
    out
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Process {
    pub pid: u32,
    pub parent: u32,
    /// Its whole path; empty if Windows does not tell.
    pub exe: String,
    /// When it started, on any clock that only goes forward.
    pub started: u64,
}

fn folder(exe: &str) -> &str {
    exe.rfind('\\').map_or("", |i| &exe[..=i])
}
/// Whether two programs, in small letters, are parts of one app: the same file, or one in or below the folder of the other.
fn related(a: &str, b: &str, windows: &str) -> bool {
    if a.is_empty() || b.is_empty() {
        return false;
    }
    if a == b {
        return true;
    }
    let (a, b) = (folder(a), folder(b));
    let (up, down) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    // Everything is below the root of a disk, and the programs of Windows only share a folder.
    // Games are below the folder of Steam, but they are not Steam.
    up.matches('\\').count() > 1 && down.starts_with(up) && !down.starts_with(windows) && down.contains("\\steamapps\\") == up.contains("\\steamapps\\")
}

/// Everything that goes when the app with the processes `own` is ended, whoever started the others first, so that nobody is
/// left to start them again. `others` are the processes of the other apps in the list; `windows` is the folder of Windows.
pub fn ends(own: &[u32], others: &[u32], all: &[Process], windows: &str) -> Vec<u32> {
    let small: Vec<Process> = all.iter().map(|p| Process { exe: p.exe.to_lowercase(), ..p.clone() }).collect();
    let windows = format!("{}\\", windows.to_lowercase().trim_end_matches('\\'));
    let find = |pid: u32| small.iter().find(|p| p.pid == pid);
    // The number of a parent that is gone may belong to somebody else by now.
    let child = |p: &Process, of: &Process| p.parent == of.pid && p.pid != of.pid && p.started >= of.started;
    let joins = |p: &Process, to: &Process| !others.contains(&p.pid) && related(&p.exe, &to.exe, &windows);

    let mut out: Vec<u32> = vec![];
    let mut seen = HashSet::new();
    let mut tops: Vec<&Process> = vec![];
    for p in own.iter().filter_map(|p| find(*p)) {
        let (mut top, mut way) = (p, HashSet::from([p.pid]));
        while let Some(up) = find(top.parent).filter(|up| child(top, up) && joins(up, top) && way.insert(up.pid)) {
            top = up;
        }
        tops.push(top);
    }
    tops.sort_by_key(|p| p.started);
    // Level by level. Whoever was asked for goes in any case.
    let asked = own.iter().filter_map(|p| find(*p));
    let mut next: Vec<&Process> = tops.into_iter().chain(asked).filter(|p| seen.insert(p.pid)).collect();
    while !next.is_empty() {
        out.extend(next.iter().map(|p| p.pid));
        let level = std::mem::take(&mut next);
        next.extend(small.iter().filter(|p| level.iter().any(|of| child(p, of) && joins(p, of)) && seen.insert(p.pid)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sign(id: &str, exe: &str, pid: u32, window: isize) -> Sign {
        Sign { id: id.into(), exe: exe.into(), pid, window: (window != 0).then_some(window) }
    }
    fn short(v: &[Running]) -> Vec<(&str, usize, &[u32])> {
        v.iter().map(|r| (r.id.as_str(), r.windows.len(), r.pids.as_slice())).collect()
    }
    fn process(pid: u32, parent: u32, exe: &str) -> Process {
        Process { pid, parent, exe: exe.into(), started: pid as u64 }
    }
    const WINDOWS: &str = r"C:\Windows";

    #[test]
    fn windows_and_icons_of_an_app_share_a_line() {
        let v = list(&[sign("Steam", r"C:\Steam\bin\steamwebhelper.exe", 2, 10), sign("Chat", r"C:\Chat\chat.exe", 5, 0), sign("Steam", r"C:\Steam\steam.exe", 1, 0)], &[]);
        assert_eq!(short(&v), [("Chat", 0, &[5][..]), ("Steam", 1, &[2, 1])]);
    }
    #[test]
    fn apps_in_one_process_end_together_and_say_so() {
        let chrome = r"C:\Chrome\chrome.exe";
        let signs = [sign("Chrome._crx_mail", chrome, 7, 1), sign("Chrome", chrome, 7, 2), sign("Notes", r"C:\Notes\notes.exe", 8, 3)];
        assert_eq!(short(&list(&signs, &[("Chrome", chrome)])), [("Chrome", 2, &[7][..]), ("Notes", 1, &[8])]);
        assert_eq!(list(&signs, &[])[0].id, "Chrome._crx_mail");
        // Nobody's process is no reason to be one app.
        assert_eq!(list(&[sign("a", "", 0, 1), sign("b", "", 0, 2)], &[]).len(), 2);
    }
    #[test]
    fn nothing_moves_under_the_pointer() {
        let run = |id: &str, windows: &[isize]| Running { id: id.into(), windows: windows.to_vec(), pids: vec![1], gone: false };
        let old = [run("a", &[1]), run("b", &[2]), run("c", &[])];
        let now = update(&old, vec![run("d", &[4]), run("c", &[]), run("b", &[])]);
        let look = |v: &[Running]| v.iter().map(|r| format!("{}{}{}", r.id, r.windows.len(), if r.gone { "-" } else { "" })).collect::<Vec<_>>().join(" ");
        assert_eq!(look(&now), "a1- b1- c0 d1 b0");
        assert!(now[0].pids.is_empty());
        // It was started again.
        assert_eq!(look(&update(&now, vec![run("a", &[9]), run("c", &[])])), "a1 b1- c0 d1- b0-");
    }
    #[test]
    fn steam_ends_from_the_top_but_its_games_go_on() {
        let all = [
            process(1, 0, r"C:\Windows\explorer.exe"),
            process(2, 1, r"C:\Program Files (x86)\Steam\steam.exe"),
            process(3, 2, r"C:\Program Files (x86)\Steam\bin\cef\cef.win7x64\steamwebhelper.exe"),
            process(4, 3, r"C:\Program Files (x86)\Steam\bin\cef\cef.win7x64\steamwebhelper.exe"),
            process(5, 2, r"C:\Program Files (x86)\Steam\steamapps\common\Game\game.exe"),
            process(6, 2, r"C:\Games\Other\other.exe"),
            process(7, 5, r"C:\Program Files (x86)\Steam\steamapps\common\Game\crash.exe"),
        ];
        assert_eq!(ends(&[3], &[], &all, WINDOWS), [2, 3, 4]);
        assert_eq!(ends(&[5], &[], &all, WINDOWS), [5, 7]);
    }
    #[test]
    fn whoever_started_an_app_is_not_part_of_it() {
        let all = [
            process(1, 0, r"C:\Windows\explorer.exe"),
            process(2, 1, r"C:\Users\a\Programs\Smooth\smooth.exe"),
            process(3, 2, r"C:\Garena\Garena\Garena.exe"),
            process(4, 3, r"C:\Garena\Games\Fire\fire.exe"),
            process(5, 1, r"C:\Windows\System32\notepad.exe"),
            process(6, 1, r"C:\Windows\System32\cmd.exe"),
            process(7, 6, r"C:\Windows\System32\charmap.exe"),
        ];
        assert_eq!(ends(&[3], &[], &all, WINDOWS), [3]);
        assert_eq!(ends(&[5], &[], &all, WINDOWS), [5]);
        assert_eq!(ends(&[7], &[], &all, WINDOWS), [7]);
        assert_eq!(ends(&[6], &[], &all, WINDOWS), [6]);
    }
    #[test]
    fn another_app_of_the_list_is_left_alone() {
        let all = [process(1, 0, r"C:\Office\outlook.exe"), process(2, 1, r"C:\Office\winword.exe"), process(3, 2, r"C:\Office\helper.exe")];
        assert_eq!(ends(&[2], &[1], &all, WINDOWS), [2, 3]);
        assert_eq!(ends(&[1], &[2], &all, WINDOWS), [1]);
    }
    #[test]
    fn a_number_that_was_used_again_is_no_parent() {
        let mut all = [process(9, 0, r"C:\App\new.exe"), process(3, 9, r"C:\App\app.exe"), process(4, 3, r"C:\App\part.exe")];
        assert_eq!(ends(&[3], &[], &all, WINDOWS), [3, 4]);
        all[0].started = 1;
        assert_eq!(ends(&[3], &[], &all, WINDOWS), [9, 3, 4]);
        // Two that claim to have started each other must not go round for ever.
        let round = [Process { started: 1, ..process(1, 2, r"C:\App\a.exe") }, Process { started: 1, ..process(2, 1, r"C:\App\b.exe") }];
        assert_eq!(ends(&[1], &[], &round, WINDOWS), [2, 1]);
        assert!(ends(&[77], &[], &round, WINDOWS).is_empty());
    }
    #[test]
    fn programs_right_on_a_disk_do_not_own_it() {
        let all = [process(1, 0, r"D:\tool.exe"), process(2, 1, r"D:\Apps\Player\player.exe"), process(3, 1, "")];
        assert_eq!(ends(&[2], &[], &all, WINDOWS), [2]);
        assert_eq!(ends(&[1], &[], &all, WINDOWS), [1]);
    }
}
