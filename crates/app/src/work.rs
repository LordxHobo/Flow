//! Changing files from the window: jobs and undoing them, renaming, typing a path, menus, dropping.
use crate::aim;
use crate::app::Flow;
use crate::field::{Field, Typed};
use crate::files::{self, Job, Outcome, Picked, Shared};
use flow_core::format::count;
use flow_core::history::title;
use flow_core::listing;
use flow_core::names;
use flow_core::undo::{Done, Undo};
use gpui::*;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub struct Running {
    id: usize,
    pub label: SharedString,
    pub shared: Arc<Shared>,
    pub since: Instant,
}

#[derive(Default)]
pub struct Work {
    pub jobs: Vec<Running>,
    next: usize,
    pub undo: Undo,
    tick: Option<Task<()>>,
    /// What was cut, as long as the clipboard is still the same.
    cut: (u32, HashSet<PathBuf>),
    pub dragged: Vec<PathBuf>,
    leaving: bool,
}

pub struct Rename {
    pub name: String,
    pub field: Entity<Field>,
    _typed: Subscription,
}

pub struct PathBar {
    pub field: Entity<Field>,
    pub hints: Vec<PathBuf>,
    pub pick: Option<usize>,
    pub wrong: bool,
    task: Option<Task<()>>,
    _typed: Subscription,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Open,
    OpenTab,
    OpenWith,
    Cut,
    Copy,
    CopyPath,
    Paste,
    Rename,
    Pin,
    Unpin,
    Delete,
    Erase,
    Properties,
    More,
    NewFolder,
    Undo,
    SelectAll,
    Refresh,
    TypePath,
}

/// What a menu is about.
#[derive(Clone, Debug, PartialEq)]
pub enum About {
    Files,
    /// The empty space of a folder.
    Space,
    /// A pin or a drive.
    Place(PathBuf),
}

pub struct Item {
    pub act: Act,
    pub label: SharedString,
    pub key: &'static str,
    /// A little room above, where a group begins.
    pub gap: bool,
    pub on: bool,
}

pub struct Menu {
    pub at: Point<Pixels>,
    pub about: About,
    pub items: Vec<Item>,
    pub pick: Option<usize>,
}

pub enum Confirm {
    Recycle(Vec<PathBuf>),
    Erase(Vec<PathBuf>),
    Leave,
}
impl Confirm {
    /// The question, what it means, and the button that goes on.
    pub fn text(&self) -> (String, &'static str, &'static str) {
        match self {
            Confirm::Recycle(v) => {
                (format!("Delete {}?", what(v)), "You can still get it back from the Recycle Bin, or with Ctrl+Z.", "Delete")
            }
            Confirm::Erase(v) => (format!("Delete {} for good?", what(v)), "This skips the Recycle Bin, so it can't be undone.", "Delete"),
            Confirm::Leave => ("Flow is still working".into(), "Closing now stops it. What is done so far stays.", "Stop and close"),
        }
    }
}

fn what(paths: &[PathBuf]) -> String {
    match paths {
        [one] => format!("“{}”", title(one)),
        many => count(many.len(), "item", "items"),
    }
}

impl Flow {
    // ---- jobs ----

    fn start(&mut self, job: Job, label: String, undoing: bool, cx: &mut Context<Self>) {
        let id = self.work.next;
        self.work.next += 1;
        let shared = Arc::new(Shared::default());
        self.work.jobs.push(Running { id, label: label.into(), shared: shared.clone(), since: Instant::now() });
        // What to stand on when what is selected is gone.
        let after = match &job {
            Job::Recycle(v) | Job::Erase(v) if !undoing => self.neighbour(v),
            _ => None,
        };
        let (window, kept) = (self.window, job.clone());
        cx.spawn(async move |this, cx| {
            let (tell, told) = async_channel::bounded(1);
            std::thread::spawn(move || tell.try_send(files::run(job, window, shared, false)));
            let out = told.recv().await.unwrap_or_else(|_| Outcome { error: Some("Something went wrong".into()), ..Default::default() });
            this.update(cx, |f, cx| f.finish(id, kept, out, after, undoing, cx)).ok();
        })
        .detach();
        if self.work.tick.is_none() {
            self.work.tick = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_millis(100)).await;
                    let going = this.update(cx, |f, cx| {
                        cx.notify();
                        !f.work.jobs.is_empty()
                    });
                    if !going.unwrap_or(false) {
                        break;
                    }
                }
                this.update(cx, |f, _| f.work.tick = None).ok();
            }));
        }
        cx.notify();
    }

    fn finish(&mut self, id: usize, job: Job, out: Outcome, after: Option<String>, undoing: bool, cx: &mut Context<Self>) {
        self.work.jobs.retain(|j| j.id != id);
        if self.work.leaving && self.work.jobs.is_empty() {
            cx.quit();
            return;
        }
        let here = self.tab().shown.clone();
        let names: Vec<String> = out.made.iter().filter(|p| p.parent() == Some(&here)).map(|p| title(p)).collect();
        if !names.is_empty() {
            if matches!(job, Job::NewFolder(..)) {
                self.rename_next = names.first().cloned();
            }
            self.tab_mut().find = names;
        } else if let Some(after) = after {
            self.tab_mut().find = vec![after];
        }
        self.load(self.active, cx).detach();

        let error = out.error.as_deref();
        let whole = out.made.len().saturating_sub(out.part);
        let done = out.done.filter(|d| !d.is_empty());
        let kept = done.clone();
        let number = if undoing { None } else { done.and_then(|d| self.work.undo.push(d)) };
        let button = |label| number.map(|n| (n, label));
        // Empty when it was stopped on purpose, in Flow or in a question from Windows.
        if error == Some("") {
            if let Some((text, label)) = stopped(&job, kept.as_ref(), whole, out.part, undoing) {
                self.say_with(text.into(), button(label), 20, cx);
            }
            cx.notify();
            return;
        }
        match (error, &kept) {
            (Some(e), _) => self.say_with(e.to_string().into(), button("Undo"), 12, cx),
            _ if undoing => self.say("Undone".into(), cx),
            (_, Some(Done::Recycled(v))) => {
                let v: Vec<PathBuf> = v.iter().map(|p| p.0.clone()).collect();
                self.say_with(format!("{} moved to the Recycle Bin", what(&v)).into(), button("Undo"), 7, cx);
            }
            // Where it went is not on screen, so it is said.
            (_, Some(Done::Copied(v))) if v[0].parent() != Some(&here) => {
                let to = v[0].parent().map(title).unwrap_or_default();
                self.say_with(format!("{} copied to {to}", what(v)).into(), button("Undo"), 7, cx);
            }
            (_, Some(Done::Moved(v))) if v[0].1.parent() != Some(&here) => {
                let to = v[0].1.parent().map(title).unwrap_or_default();
                let v: Vec<PathBuf> = v.iter().map(|p| p.0.clone()).collect();
                self.say_with(format!("{} moved to {to}", what(&v)).into(), button("Undo"), 7, cx);
            }
            _ => {}
        }
        cx.notify();
    }

    /// Takes back one thing, or the last one.
    pub fn undo(&mut self, number: Option<u64>, cx: &mut Context<Self>) {
        let done = match number {
            Some(n) => self.work.undo.take(n),
            None => self.work.undo.pop(),
        };
        self.toast = None;
        match done {
            Some(done) => {
                let label = format!("Undoing {}", done.word());
                self.start(done.back().into(), label, true, cx);
            }
            None => self.say("Nothing to undo".into(), cx),
        }
    }

    /// The entry after those that go, or the one before.
    fn neighbour(&self, gone: &[PathBuf]) -> Option<String> {
        let tab = self.tab();
        let gone: HashSet<String> = gone.iter().map(|p| title(p)).collect();
        let last = tab.entries.iter().rposition(|e| gone.contains(&e.name))?;
        let stays = |e: &&listing::Entry| !gone.contains(&e.name);
        tab.entries[last..].iter().find(stays).or_else(|| tab.entries[..last].iter().rev().find(stays)).map(|e| e.name.clone())
    }

    /// Asks first when something is still being done.
    pub fn may_leave(&mut self, cx: &mut Context<Self>) -> bool {
        if self.work.jobs.is_empty() || self.work.leaving {
            return true;
        }
        self.menu = None;
        self.confirm = Some(Confirm::Leave);
        cx.notify();
        false
    }

    pub fn answer(&mut self, yes: bool, cx: &mut Context<Self>) {
        match self.confirm.take() {
            Some(Confirm::Recycle(v)) if yes => {
                let label = format!("Deleting {}", what(&v));
                self.start(Job::Recycle(v), label, false, cx);
            }
            Some(Confirm::Erase(v)) if yes => {
                let label = format!("Deleting {}", what(&v));
                self.start(Job::Erase(v), label, false, cx);
            }
            Some(Confirm::Leave) if yes => {
                if self.work.jobs.is_empty() {
                    cx.quit();
                    return;
                }
                // The jobs get a moment to stop between two files.
                self.work.leaving = true;
                self.work.jobs.iter().for_each(|j| j.shared.stop());
                cx.spawn(async move |_, cx| {
                    cx.background_executor().timer(Duration::from_secs(5)).await;
                    cx.update(|cx| cx.quit());
                })
                .detach();
            }
            _ => {}
        }
        cx.notify();
    }

    // ---- what is selected, and the clipboard ----

    pub fn chosen(&self) -> Vec<PathBuf> {
        let tab = self.tab();
        tab.entries.iter().filter(|e| tab.sel.has(&e.name)).map(|e| tab.shown.join(&e.name)).collect()
    }
    /// Cut files are faint until they are pasted.
    pub fn is_cut(&self, path: &Path) -> bool {
        self.work.cut.1.contains(path)
    }
    /// Something else may have been copied since, here or in another program.
    pub fn check_cut(&mut self) {
        if !self.work.cut.1.is_empty() && files::clipboard_stamp() != self.work.cut.0 {
            self.work.cut.1.clear();
        }
    }
    fn clip(&mut self, cut: bool, cx: &mut Context<Self>) {
        let paths = self.chosen();
        if paths.is_empty() {
            return;
        }
        if !files::copy_files(&paths, cut, self.window) {
            self.say("Another program is using the clipboard. Try again.".into(), cx);
            return;
        }
        self.work.cut = (files::clipboard_stamp(), if cut { paths.iter().cloned().collect() } else { HashSet::new() });
        if !cut {
            self.say(format!("{} copied", what(&paths)).into(), cx);
        }
        cx.notify();
    }
    fn paste(&mut self, to: PathBuf, cx: &mut Context<Self>) {
        let Some((from, cut)) = files::copied_files(self.window).filter(|(v, _)| !v.is_empty()) else { return };
        if self.put(from, to, !cut, cx) && cut {
            files::clear_clipboard(self.window);
            self.work.cut.1.clear();
        }
    }

    /// Copies or moves. False when there was nothing to do.
    fn put(&mut self, from: Vec<PathBuf>, to: PathBuf, copy: bool, cx: &mut Context<Self>) -> bool {
        if !copy && from.iter().all(|f| f.parent() == Some(&to)) {
            return false;
        }
        if names::swallows_itself(&from, &to) {
            self.say("A folder can't go into itself".into(), cx);
            return false;
        }
        let label = format!("{} {} to {}", if copy { "Copying" } else { "Moving" }, what(&from), title(&to));
        let job = if copy { Job::Copy { from, to } } else { Job::Move { from, to } };
        self.start(job, label, false, cx);
        true
    }

    // ---- dragging ----

    pub fn drag(&mut self, ix: usize) {
        let tab = self.tab();
        let Some(entry) = tab.entries.get(ix) else { return };
        self.work.dragged = if tab.sel.has(&entry.name) { self.chosen() } else { vec![tab.shown.join(&entry.name)] };
    }
    /// `outside`: it comes from another program.
    pub fn drop_on(&mut self, from: Vec<PathBuf>, to: PathBuf, outside: bool, window: &Window, cx: &mut Context<Self>) {
        // Back where it was taken from.
        if from.is_empty() || from.contains(&to) {
            return;
        }
        match aim::kind(&from, &to, outside, window.modifiers()) {
            names::Drop::Copy => drop(self.put(from, to, true, cx)),
            names::Drop::Move => drop(self.put(from, to, false, cx)),
            names::Drop::Nothing if names::swallows_itself(&from, &to) => self.say("A folder can't go into itself".into(), cx),
            names::Drop::Nothing => {}
        }
    }
    pub fn dragged_away(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = std::mem::take(&mut self.work.dragged);
        if paths.is_empty() || !cfg!(windows) {
            return;
        }
        cx.stop_active_drag(window);
        // Later, when nothing of this is borrowed: the window goes on living while Windows drags.
        cx.spawn(async move |_, _| files::drag_out(&paths)).detach();
    }

    // ---- renaming ----

    pub fn begin_rename(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.tab().entries.iter().find(|e| e.name == name) else { return };
        let select = names::stem_len(&name, entry.is_dir);
        let field = cx.new(|cx| Field::new(name.clone(), select, window, cx));
        let typed = cx.subscribe_in(&field, window, |f, _, event: &Typed, window, cx| match event {
            Typed::Enter => f.end_rename(true, true, window, cx),
            Typed::Escape => f.end_rename(false, true, window, cx),
            // Looking something up in another window is no reason to stop.
            Typed::Left if window.is_window_active() => f.end_rename(true, false, window, cx),
            _ => {}
        });
        self.menu = None;
        self.path = None;
        self.rename = Some(Rename { name, field, _typed: typed });
        self.reveal();
        cx.notify();
    }
    /// `stay`: with a name that will not do, the field stays open to put it right.
    fn end_rename(&mut self, keep: bool, stay: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(r) = &self.rename else { return };
        let (old, new) = (r.name.clone(), r.field.read(cx).text().trim().to_string());
        if keep && new != old {
            if let Some(why) = names::wrong_with(&new) {
                self.say(why.into(), cx);
                if stay {
                    return;
                }
            } else {
                let path = self.tab().shown.join(&old);
                self.start(Job::Rename(path, new.clone()), format!("Renaming to {new}"), false, cx);
            }
        }
        self.rename = None;
        if stay {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }
    fn new_folder(&mut self, cx: &mut Context<Self>) {
        let tab = self.tab();
        if tab.error.is_some() {
            return;
        }
        let name = names::unused("New folder", tab.all().iter().map(|e| e.name.as_str()));
        let parent = tab.shown.clone();
        self.start(Job::NewFolder(parent, name), "Making a folder".into(), false, cx);
    }

    // ---- typing a path ----

    pub fn type_path(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.tab().history.at().to_string_lossy().into_owned();
        let field = cx.new(|cx| Field::new(text.clone(), text.len(), window, cx));
        let typed = cx.subscribe_in(&field, window, |f, _, event: &Typed, window, cx| f.path_typed(*event, window, cx));
        self.menu = None;
        self.rename = None;
        self.path = Some(PathBar { field, hints: Vec::new(), pick: None, wrong: false, task: None, _typed: typed });
        cx.notify();
    }
    pub fn end_path(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.path.take().is_some() {
            window.focus(&self.focus, cx);
            cx.notify();
        }
    }
    fn path_typed(&mut self, event: Typed, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bar) = &mut self.path else { return };
        let many = bar.hints.len();
        match event {
            Typed::Changed => self.hint(cx),
            Typed::Escape => self.end_path(window, cx),
            Typed::Left => {
                if window.is_window_active() {
                    self.path = None;
                }
            }
            Typed::Down if many > 0 => bar.pick = Some(bar.pick.map_or(0, |p| (p + 1) % many)),
            Typed::Up if many > 0 => bar.pick = Some(bar.pick.map_or(many - 1, |p| (p + many - 1) % many)),
            Typed::Tab => {
                if let Some(hint) = bar.hints.get(bar.pick.unwrap_or(0)) {
                    let mut text = hint.to_string_lossy().into_owned();
                    if !text.ends_with(std::path::MAIN_SEPARATOR) {
                        text.push(std::path::MAIN_SEPARATOR);
                    }
                    bar.field.clone().update(cx, |f, cx| f.set(text, cx));
                    self.hint(cx);
                }
            }
            Typed::Enter => match bar.pick.and_then(|p| bar.hints.get(p)).cloned() {
                Some(hint) => self.go_typed(hint, window, cx),
                None => self.look_up(window, cx),
            },
            _ => {}
        }
        cx.notify();
    }
    pub fn go_typed(&mut self, to: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.end_path(window, cx);
        self.go(to, cx);
    }
    fn typed_path(&self, text: &str) -> Option<PathBuf> {
        names::typed_path(text, self.tab().history.at(), &self.home, |v| std::env::var(v).ok())
    }
    /// A folder is opened. A file is selected in its folder.
    fn look_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bar) = &self.path else { return };
        let Some(path) = self.typed_path(bar.field.read(cx).text()) else { return };
        let task = cx.spawn_in(window, async move |this, cx| {
            let asked = path.clone();
            let is = cx.background_spawn(async move { std::fs::metadata(&asked).ok().map(|m| m.is_dir()) }).await;
            this.update_in(cx, |f, window, cx| match (is, path.parent()) {
                (Some(true), _) => f.go_typed(path, window, cx),
                (Some(false), Some(parent)) => {
                    let name = title(&path);
                    f.end_path(window, cx);
                    f.tab_mut().history.go(parent.into());
                    f.moved(Some(name), cx);
                }
                _ => {
                    if let Some(bar) = &mut f.path {
                        bar.wrong = true;
                    }
                    f.say("There is nothing at this path".into(), cx);
                }
            })
            .ok();
        });
        if let Some(bar) = &mut self.path {
            bar.task = Some(task);
        }
    }
    /// The folders that what was typed may become.
    fn hint(&mut self, cx: &mut Context<Self>) {
        let Some(bar) = &self.path else { return };
        let text = bar.field.read(cx).text().to_string();
        let cut = text.rfind(['/', '\\']).map_or(0, |i| i + 1);
        let start = text[cut..].trim_end_matches('"').to_lowercase();
        let folder = if cut == 0 { Some(self.tab().history.at().to_path_buf()) } else { self.typed_path(&text[..cut]) };
        let hidden = self.settings.show_hidden || start.starts_with('.');
        let task = folder.filter(|_| cut > 0 || !start.is_empty()).map(|folder| {
            cx.spawn(async move |this, cx| {
                let hints = cx
                    .background_spawn(async move {
                        let all = listing::read(&folder).unwrap_or_default();
                        let some: Vec<_> = all.into_iter().filter(|e| e.is_dir && e.name.to_lowercase().starts_with(&start)).collect();
                        let shown = listing::arrange(&some, Default::default(), hidden);
                        shown.into_iter().take(8).map(|e| folder.join(e.name)).collect::<Vec<_>>()
                    })
                    .await;
                this.update(cx, |f, cx| {
                    if let Some(bar) = &mut f.path {
                        bar.hints = hints;
                        cx.notify();
                    }
                })
                .ok();
            })
        });
        if let Some(bar) = &mut self.path {
            bar.wrong = false;
            bar.pick = None;
            if task.is_none() {
                bar.hints.clear();
            }
            bar.task = task;
        }
        cx.notify();
    }

    // ---- menus ----

    /// A right click on an entry.
    pub fn menu_on(&mut self, ix: usize, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(name) = self.tab().entries.get(ix).map(|e| e.name.clone()) else { return };
        if !self.tab().sel.has(&name) {
            self.tab_mut().sel.only(&name);
            self.selection_changed(true, cx);
        }
        self.show_menu(About::Files, at, cx);
    }
    pub fn menu_by_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let size = window.viewport_size();
        let at = point(size.width * 0.35, size.height * 0.3);
        self.show_menu(if self.tab().sel.is_empty() { About::Space } else { About::Files }, at, cx);
    }
    pub fn show_menu(&mut self, about: About, at: Point<Pixels>, cx: &mut Context<Self>) {
        let mut items = Vec::new();
        let mut add = |act, label: &str, key, gap, on| items.push(Item { act, label: label.to_string().into(), key, gap, on });
        let undo = self.work.undo.last().map(|d| format!("Undo {}", d.word()));
        let paste = files::copied_files(self.window).is_some_and(|(v, _)| !v.is_empty());
        let pinned = |p: &PathBuf| self.pins().contains(p);
        match &about {
            About::Files => {
                let tab = self.tab();
                let one = tab.sel.single(&tab.entries);
                let folder = one.filter(|e| e.is_dir).map(|e| tab.shown.join(&e.name));
                add(Act::Open, "Open", "Enter", false, one.is_some());
                match &folder {
                    Some(_) => add(Act::OpenTab, "Open in new tab", "Ctrl+Enter", false, true),
                    None if one.is_some() => add(Act::OpenWith, "Open with…", "", false, true),
                    None => {}
                }
                add(Act::Cut, "Cut", "Ctrl+X", true, true);
                add(Act::Copy, "Copy", "Ctrl+C", false, true);
                if folder.is_some() && paste {
                    add(Act::Paste, "Paste into folder", "", false, true);
                }
                add(Act::CopyPath, if one.is_some() { "Copy path" } else { "Copy paths" }, "Ctrl+Shift+C", false, true);
                add(Act::Rename, "Rename", "F2", true, one.is_some());
                match &folder {
                    Some(p) if pinned(p) => add(Act::Unpin, "Unpin from sidebar", "", false, true),
                    Some(_) => add(Act::Pin, "Pin to sidebar", "", false, true),
                    None => {}
                }
                add(Act::Delete, "Delete", "Del", false, true);
                add(Act::Properties, "Properties", "Alt+Enter", true, true);
                add(Act::More, "More Windows options", "", false, true);
            }
            About::Space => {
                let here = &self.tab().shown;
                add(Act::NewFolder, "New folder", "Ctrl+Shift+N", false, true);
                add(Act::Paste, "Paste", "Ctrl+V", false, paste);
                if let Some(undo) = &undo {
                    add(Act::Undo, undo, "Ctrl+Z", false, true);
                }
                add(Act::SelectAll, "Select all", "Ctrl+A", true, !self.tab().entries.is_empty());
                add(Act::Refresh, "Refresh", "F5", false, true);
                add(Act::CopyPath, "Copy path of this folder", "", true, true);
                if pinned(here) {
                    add(Act::Unpin, "Unpin from sidebar", "", false, true);
                } else {
                    add(Act::Pin, "Pin to sidebar", "", false, true);
                }
                add(Act::Properties, "Properties", "", true, true);
                add(Act::More, "More Windows options", "", false, true);
            }
            About::Place(p) => {
                add(Act::Open, "Open", "", false, true);
                add(Act::OpenTab, "Open in new tab", "", false, true);
                add(Act::CopyPath, "Copy path", "", true, true);
                if pinned(p) {
                    add(Act::Unpin, "Unpin from sidebar", "", false, true);
                } else {
                    add(Act::Pin, "Pin to sidebar", "", false, true);
                }
                add(Act::Properties, "Properties", "", true, true);
                add(Act::More, "More Windows options", "", false, true);
            }
        }
        self.menu = Some(Menu { at, about, items, pick: None });
        cx.notify();
    }
    pub fn overlay_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.confirm.is_some() {
            match key {
                "enter" => self.answer(true, cx),
                "escape" => self.answer(false, cx),
                _ => {}
            }
            return;
        }
        let Some(menu) = &mut self.menu else { return };
        let n = menu.items.len();
        let step = |from: usize, by: usize| (1..=n).map(|i| (from + i * by) % n).find(|&i| menu.items[i].on);
        match key {
            "down" => menu.pick = step(menu.pick.unwrap_or(n - 1), 1),
            "up" => menu.pick = step(menu.pick.unwrap_or(0), n - 1),
            "enter" => {
                if let Some(act) = menu.pick.map(|p| menu.items[p].act) {
                    self.picked(act, window, cx);
                }
            }
            "escape" => self.menu = None,
            _ => {}
        }
        cx.notify();
    }
    /// Something in the open menu was chosen.
    pub fn picked(&mut self, act: Act, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.menu.take() else { return };
        cx.notify();
        let here = self.tab().shown.clone();
        // Most of what is done is done to what is selected. These menus are about something else.
        let place = match menu.about {
            About::Files => {
                self.menu_paste = act == Act::Paste;
                return self.act(act, window, cx);
            }
            About::Space if matches!(act, Act::CopyPath | Act::Pin | Act::Unpin | Act::Properties | Act::More) => here,
            About::Space => return self.act(act, window, cx),
            About::Place(p) => p,
        };
        match act {
            Act::Open => self.go(place, cx),
            Act::OpenTab => self.open_tab(place, true, cx),
            Act::CopyPath => self.copy_paths(&[place], cx),
            Act::Pin => self.pin(place, None, cx),
            Act::Unpin => self.unpin_path(&place, cx),
            Act::Properties => drop(std::thread::spawn(move || files::properties(vec![place]))),
            Act::More => self.more(Vec::new(), Some(place), cx),
            _ => {}
        }
    }
    fn more(&mut self, paths: Vec<PathBuf>, folder: Option<PathBuf>, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let (tell, told) = async_channel::bounded(1);
            std::thread::spawn(move || tell.try_send(files::windows_menu(paths, folder)));
            if told.recv().await == Ok(Picked::Rename) {
                this.update(cx, |f, cx| {
                    f.rename_next = f.chosen().first().map(|p| title(p));
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }
    fn copy_paths(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        let text: Vec<String> = paths.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        cx.write_to_clipboard(ClipboardItem::new_string(text.join(if cfg!(windows) { "\r\n" } else { "\n" })));
        self.say(if paths.len() == 1 { "Path copied" } else { "Paths copied" }.into(), cx);
    }
    fn unpin_path(&mut self, path: &Path, cx: &mut Context<Self>) {
        if let Some(ix) = self.pins().iter().position(|p| p == path) {
            self.unpin(ix, cx);
        }
    }

    /// Does something to what is selected.
    pub fn act(&mut self, act: Act, window: &mut Window, cx: &mut Context<Self>) {
        let paths = self.chosen();
        let tab = self.tab();
        let one = tab.sel.single(&tab.entries).cloned();
        let folder = one.as_ref().filter(|e| e.is_dir).map(|e| tab.shown.join(&e.name));
        match act {
            Act::Paste => {
                // Ctrl+V always means here; the menu of a folder means that folder.
                let to = folder.filter(|_| self.menu_paste).unwrap_or_else(|| self.tab().shown.clone());
                self.menu_paste = false;
                self.paste(to, cx);
            }
            Act::Undo => self.undo(None, cx),
            Act::NewFolder => self.new_folder(cx),
            Act::TypePath => self.type_path(window, cx),
            Act::Refresh => self.load(self.active, cx).detach(),
            Act::SelectAll => {
                let entries = self.tab().entries.clone();
                self.tab_mut().sel.all(&entries);
                self.selection_changed(false, cx);
            }
            Act::CopyPath if paths.is_empty() => self.copy_paths(&[self.tab().shown.clone()], cx),
            Act::Properties if paths.is_empty() => {
                let here = self.tab().shown.clone();
                std::thread::spawn(move || files::properties(vec![here]));
            }
            _ if paths.is_empty() => {}
            Act::Open => {
                if let Some(ix) = one.and_then(|o| self.tab().entries.iter().position(|e| e.name == o.name)) {
                    self.open(ix, cx);
                }
            }
            Act::OpenTab => folder.into_iter().for_each(|p| self.open_tab(p, true, cx)),
            Act::OpenWith => {
                let path = paths[0].clone();
                std::thread::spawn(move || files::open_with(path));
            }
            Act::Cut => self.clip(true, cx),
            Act::Copy => self.clip(false, cx),
            Act::CopyPath => self.copy_paths(&paths, cx),
            Act::Rename => {
                // Of several, the one the keyboard is on.
                let tab = self.tab();
                let at = tab.sel.cursor(&tab.entries).map(|i| tab.entries[i].name.clone()).filter(|n| tab.sel.has(n));
                let name = at.unwrap_or_else(|| title(&paths[0]));
                self.begin_rename(name, window, cx);
            }
            Act::Pin => folder.into_iter().for_each(|p| self.pin(p, None, cx)),
            Act::Unpin => folder.into_iter().for_each(|p| self.unpin_path(&p, cx)),
            Act::Delete if self.settings.ask_delete => self.confirm = Some(Confirm::Recycle(paths)),
            Act::Delete => {
                let label = format!("Deleting {}", what(&paths));
                self.start(Job::Recycle(paths), label, false, cx);
            }
            Act::Erase => self.confirm = Some(Confirm::Erase(paths)),
            Act::Properties => drop(std::thread::spawn(move || files::properties(paths))),
            Act::More => self.more(paths, None, cx),
        }
        cx.notify();
    }
}

/// What to say after a stop, and what the button about it is called. Nothing when nothing happened
/// that is worth it.
fn stopped(job: &Job, done: Option<&Done>, whole: usize, part: usize, undoing: bool) -> Option<(String, &'static str)> {
    if undoing {
        return Some(("Stopped. Not everything was put back".into(), ""));
    }
    let (from, word, one, many) = match job {
        Job::Copy { from, .. } => (from, "copied", "Remove it", "Remove them"),
        Job::Move { from, .. } => (from, "moved", "Move it back", "Move them back"),
        Job::Recycle(from) => (from, "deleted", "Bring it back", "Bring them back"),
        Job::Erase(_) => return Some(("Stopped. What was deleted until then is gone".into(), "")),
        _ => return None,
    };
    // Only what is new can be taken back, and the button is about that.
    let new = match done {
        Some(Done::Copied(v)) => v.len(),
        Some(Done::Moved(v) | Done::Recycled(v)) => v.len(),
        _ => 0,
    };
    let whole = if matches!(job, Job::Recycle(_)) { new } else { whole };
    let text = match (whole, part, from.as_slice()) {
        (0, 0, _) => format!("Stopped. Nothing was {word}"),
        (0, _, [single]) => format!("Stopped. Part of {} was {word}", what(std::slice::from_ref(single))),
        _ => format!("Stopped. {whole} of {} {word}", count(from.len(), "item", "items")),
    };
    Some((text, if new == 1 { one } else { many }))
}

#[cfg(test)]
mod tests {
    // Not everything: GPUI has a `test` of its own.
    use super::{Done, Job, PathBuf, stopped};

    #[test]
    fn after_a_stop() {
        let p = |n: usize| (0..n).map(|i| PathBuf::from(format!("/a/{i}"))).collect::<Vec<_>>();
        let copy = |n| Job::Copy { from: p(n), to: "/b".into() };
        let say = |job: &Job, done: Option<Done>, whole, part| stopped(job, done.as_ref(), whole, part, false).unwrap();
        assert_eq!(say(&copy(40), Some(Done::Copied(p(12))), 12, 0), ("Stopped. 12 of 40 items copied".into(), "Remove them"));
        assert_eq!(say(&copy(1), None, 0, 0).0, "Stopped. Nothing was copied");
        assert_eq!(say(&copy(1), Some(Done::Copied(p(1))), 0, 1), ("Stopped. Part of “0” was copied".into(), "Remove it"));
        let moved = Done::Moved(vec![("/a/0".into(), "/b/0".into()), ("/a/1".into(), "/b/1".into())]);
        assert_eq!(
            say(&Job::Move { from: p(5), to: "/b".into() }, Some(moved), 1, 1),
            ("Stopped. 1 of 5 items moved".into(), "Move them back")
        );
    }
}
