//! What Flow knows and does. How it looks is in `view.rs`.
use crate::media::{self, Key, Thumbs};
use crate::platform::{self, Drive};
use crate::watch::Watcher;
use crate::work::{Act, Confirm, Menu, PathBar, Rename, Work};
use flow_core::band::{self, Area};
use flow_core::cache::Cache;
use flow_core::history::{self, History};
use flow_core::kind::{self, Preview};
use flow_core::listing::{self, Entry, ListError, SortBy};
use flow_core::select::Selection;
use flow_core::settings::{self, Place, Settings, View};
use gpui::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A folder opened before is shown at once when it has at most this many entries; putting more of
/// them in order would hold up the window.
const AT_ONCE: usize = 4000;
/// So long the old folder stays while a slow one is read, so that fast ones never flash.
const PATIENCE: Duration = Duration::from_millis(120);
/// The panel moves everything beside it, so with the mouse it waits until this cannot be the first
/// half of a double click.
const PANEL_WAIT: Duration = Duration::from_millis(280);
const TYPING: Duration = Duration::from_millis(900);

pub struct Tab {
    pub id: usize,
    pub history: History,
    /// The folder `entries` belong to. Differs from where the tab is while that is being read.
    pub shown: PathBuf,
    raw: Arc<Vec<Entry>>,
    pub entries: Arc<Vec<Entry>>,
    pub error: Option<ListError>,
    /// Being read for so long that it should be said.
    pub slow: bool,
    loading: bool,
    run: u64,
    /// To be selected as soon as they are there.
    pub find: Vec<String>,
    pub sel: Selection,
    pub scroll: UniformListScrollHandle,
}

impl Tab {
    fn new(id: usize, at: PathBuf) -> Self {
        Tab {
            id,
            shown: at.clone(),
            history: History::new(at),
            raw: Arc::default(),
            entries: Arc::default(),
            error: None,
            slow: false,
            loading: false,
            run: 0,
            find: Vec::new(),
            sel: Selection::default(),
            scroll: UniformListScrollHandle::new(),
        }
    }
    /// Hidden ones too.
    pub fn all(&self) -> &[Entry] {
        &self.raw
    }
    pub fn empty(&self) -> bool {
        self.entries.is_empty() && !self.loading && self.error.is_none()
    }
}

pub struct Band {
    /// In the list, wherever that has scrolled to.
    from: (f32, f32),
    start: Point<Pixels>,
    at: Point<Pixels>,
    /// What was selected already, with Ctrl.
    base: Vec<String>,
    pub drawn: bool,
    touched: Vec<usize>,
    roll: Option<Task<()>>,
}

pub enum Content {
    Loading,
    Image(Arc<RenderImage>),
    Svg(PathBuf),
    Text(SharedString),
    Failed,
}

pub struct Panel {
    key: Key,
    pub entry: Entry,
    pub content: Content,
    pub pixels: Option<(u32, u32)>,
}

pub struct Flow {
    pub focus: FocusHandle,
    pub settings: Settings,
    file: PathBuf,
    pub home: PathBuf,
    pub tabs: Vec<Tab>,
    pub active: usize,
    next_id: usize,
    closed: Vec<PathBuf>,
    cache: Cache,
    watcher: Watcher,
    pub drives: Vec<(PathBuf, Option<Drive>)>,
    pub thumbs: Thumbs,
    pub panel: Option<Panel>,
    panel_task: Option<Task<()>>,
    pub settings_open: bool,
    /// And a button that undoes what it is about.
    pub toast: Option<(SharedString, Option<(u64, &'static str)>)>,
    toast_task: Option<Task<()>>,
    save_task: Option<Task<()>>,
    typed: String,
    typed_at: Instant,
    /// The entry the last click was on. A double click opens this one, whatever has moved under the pointer.
    clicked: Option<String>,
    /// How many fit beside each other in the grid, as last drawn.
    pub columns: usize,
    /// The row of tabs, which scrolls when there are too many.
    pub strip: ScrollHandle,
    /// What the row was last scrolled for: how many tabs, which one, and how much room.
    pub strip_for: (usize, usize, Pixels),
    /// Dragging the scroll bar: where the pointer and the list were when it began.
    pub bar: Option<(Pixels, Pixels)>,
    /// A box that is being drawn to select what it touches.
    pub band: Option<Band>,
    /// The mouse went down on an icon or a name, which drags the file instead.
    pub grip: bool,
    /// One was drawn since the mouse last went down, so what follows is no click.
    banded: bool,
    pub took: Option<Duration>,
    /// The window itself, for Windows.
    pub window: isize,
    pub work: Work,
    pub rename: Option<Rename>,
    /// A name to start renaming, once there is a window to do it in.
    pub rename_next: Option<String>,
    pub path: Option<PathBar>,
    pub menu: Option<Menu>,
    /// Paste was picked in the menu of a folder, so it means into that one.
    pub menu_paste: bool,
    pub confirm: Option<Confirm>,
    _subs: Vec<Subscription>,
    _tasks: Vec<Task<()>>,
}

impl Flow {
    pub fn new(mut settings: Settings, file: PathBuf, open: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let home = platform::home();
        if settings.pins.is_none() {
            settings.pins = Some(platform::usual_pins());
        }
        let mut places = if settings.restore_tabs { settings.tabs.clone() } else { Vec::new() };
        let mut active = settings.active_tab;
        if let Some(open) = open {
            places.push(open);
            active = places.len() - 1;
        }
        if places.is_empty() {
            places.push(home.clone());
        }
        let tabs: Vec<Tab> = places.into_iter().enumerate().map(|(id, at)| Tab::new(id, at)).collect();
        let (watcher, changes) = Watcher::new();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);

        let on_change = cx.spawn(async move |this, cx| {
            while changes.recv().await.is_ok() {
                // Changes come in crowds. They are waited for, and read once.
                cx.background_executor().timer(Duration::from_millis(120)).await;
                while changes.try_recv().is_ok() {}
                let Ok(reading) = this.update(cx, |f, cx| f.load(f.active, cx)) else { break };
                reading.await;
            }
        });
        let on_drives = cx.spawn(async move |this, cx| {
            let mut round = 0u32;
            loop {
                let roots = cx.background_spawn(async { platform::drive_roots() }).await;
                let Ok(new) = this.update(cx, |f, cx| f.set_drives(roots, round.is_multiple_of(10), cx)) else { break };
                for root in new {
                    let this = this.clone();
                    // Each on its own, so that one slow drive does not hold up the others.
                    cx.spawn(async move |cx| {
                        let path = root.clone();
                        let drive = cx.background_spawn(async move { platform::drive(&path) }).await;
                        this.update(cx, |f, cx| f.set_drive(root, drive, cx)).ok();
                    })
                    .detach();
                }
                round += 1;
                cx.background_executor().timer(Duration::from_secs(3)).await;
            }
        });
        let subs = vec![
            cx.observe_window_bounds(window, |f, window, cx| {
                let (b, maximized) = match window.window_bounds() {
                    WindowBounds::Windowed(b) => (b, false),
                    WindowBounds::Maximized(b) | WindowBounds::Fullscreen(b) => (b, true),
                };
                f.settings.window =
                    Some(Place { x: b.origin.x.into(), y: b.origin.y.into(), w: b.size.width.into(), h: b.size.height.into(), maximized });
                f.save_soon(cx);
            }),
            cx.on_app_quit(|f, _| {
                f.save_now();
                async {}
            }),
        ];
        let this = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| this.update(cx, |f, cx| f.may_leave(cx)).unwrap_or(true));
        let mut flow = Flow {
            focus,
            settings,
            file,
            home,
            active: active.min(tabs.len() - 1),
            next_id: tabs.len(),
            tabs,
            closed: Vec::new(),
            cache: Cache::default(),
            watcher,
            drives: Vec::new(),
            thumbs: Thumbs::default(),
            panel: None,
            panel_task: None,
            settings_open: false,
            toast: None,
            toast_task: None,
            save_task: None,
            typed: String::new(),
            typed_at: Instant::now(),
            clicked: None,
            columns: 1,
            strip: ScrollHandle::new(),
            strip_for: Default::default(),
            bar: None,
            band: None,
            grip: false,
            banded: false,
            took: None,
            window: native(window),
            work: Work::default(),
            rename: None,
            rename_next: None,
            path: None,
            menu: None,
            menu_paste: false,
            confirm: None,
            _subs: subs,
            _tasks: vec![on_change, on_drives],
        };
        flow.load(flow.active, cx).detach();
        flow.watch();
        crate::files::take_drops(flow.window);
        flow
    }

    pub fn tab(&self) -> &Tab {
        &self.tabs[self.active]
    }
    pub fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }

    // ---- folders ----

    fn watch(&self) {
        self.watcher.watch(self.tab().history.at().to_path_buf());
    }

    /// Reads the folder a tab is in. What is known of it already is shown right away.
    pub fn load(&mut self, ix: usize, cx: &mut Context<Self>) -> Task<()> {
        let Some(tab) = self.tabs.get_mut(ix) else { return Task::ready(()) };
        tab.run += 1;
        tab.loading = true;
        let (id, run, path) = (tab.id, tab.run, tab.history.at().to_path_buf());
        let (order, hidden) = (self.settings.order, self.settings.show_hidden);
        let started = Instant::now();
        if tab.shown != path || tab.raw.is_empty() {
            match self.cache.get(&path) {
                Some(raw) if raw.len() <= AT_ONCE => {
                    let entries = listing::arrange(&raw, order, hidden);
                    self.show(ix, path.clone(), Ok((raw, entries)), cx);
                    self.took = Some(started.elapsed());
                }
                _ => {
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(PATIENCE).await;
                        this.update(cx, |f, cx| {
                            if let Some(tab) = f.tabs.iter_mut().find(|t| t.id == id && t.run == run && t.loading) {
                                tab.shown = tab.history.at().to_path_buf();
                                (tab.raw, tab.entries) = Default::default();
                                tab.error = None;
                                tab.slow = true;
                                cx.notify();
                            }
                        })
                        .ok();
                    })
                    .detach();
                }
            }
        }
        cx.spawn(async move |this, cx| {
            let folder = path.clone();
            let read = cx
                .background_spawn(async move {
                    let raw = listing::read(&folder)?;
                    let entries = listing::arrange(&raw, order, hidden);
                    Ok((Arc::new(raw), entries))
                })
                .await;
            this.update(cx, |f, cx| {
                match &read {
                    Ok((raw, _)) => f.cache.put(path.clone(), raw.clone()),
                    Err(_) => f.cache.forget(&path),
                }
                let Some(ix) = f.tabs.iter().position(|t| t.id == id && t.run == run) else { return };
                let first = f.tabs[ix].shown != path || f.tabs[ix].slow;
                f.tabs[ix].loading = false;
                f.tabs[ix].slow = false;
                f.show(ix, path, read, cx);
                if first && ix == f.active {
                    f.took = Some(started.elapsed());
                }
                if (order, hidden) != (f.settings.order, f.settings.show_hidden) {
                    f.arrange(cx);
                }
            })
            .ok();
        })
    }

    #[allow(clippy::type_complexity)]
    fn show(&mut self, ix: usize, path: PathBuf, read: Result<(Arc<Vec<Entry>>, Vec<Entry>), ListError>, cx: &mut Context<Self>) {
        let tab = &mut self.tabs[ix];
        let new = tab.shown != path;
        tab.shown = path;
        match read {
            Ok((raw, entries)) => {
                tab.error = None;
                tab.raw = raw;
                tab.entries = Arc::new(entries);
            }
            Err(e) => {
                tab.error = Some(e);
                (tab.raw, tab.entries) = Default::default();
            }
        }
        if new {
            tab.scroll = UniformListScrollHandle::new();
        }
        tab.sel.keep(&tab.entries);
        // Windows may have changed the case of a name.
        let wanted: Vec<String> = tab.find.iter().map(|n| n.to_lowercase()).collect();
        let found: Vec<String> = if wanted.is_empty() {
            Vec::new()
        } else {
            tab.entries.iter().filter(|e| wanted.contains(&e.name.to_lowercase())).map(|e| e.name.clone()).collect()
        };
        if !found.is_empty() {
            tab.find.clear();
            tab.sel.set(found);
            if ix == self.active {
                self.reveal();
            }
        }
        if ix == self.active {
            self.selection_changed(false, cx);
        }
        cx.notify();
    }

    /// Puts what is there in another order.
    fn arrange(&mut self, cx: &mut Context<Self>) {
        let tab = self.tab();
        let (id, run, raw) = (tab.id, tab.run, tab.raw.clone());
        let (order, hidden) = (self.settings.order, self.settings.show_hidden);
        cx.spawn(async move |this, cx| {
            let entries = cx.background_spawn(async move { listing::arrange(&raw, order, hidden) }).await;
            this.update(cx, |f, cx| {
                if (order, hidden) != (f.settings.order, f.settings.show_hidden) {
                    return;
                }
                if let Some(tab) = f.tabs.iter_mut().find(|t| t.id == id && t.run == run) {
                    tab.sel.keep(&entries);
                    tab.entries = Arc::new(entries);
                    f.selection_changed(false, cx);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub fn moved(&mut self, find: Option<String>, cx: &mut Context<Self>) {
        self.band = None;
        let tab = self.tab_mut();
        tab.sel.clear();
        tab.find = find.into_iter().collect();
        self.clicked = None;
        self.menu = None;
        self.typed.clear();
        self.load(self.active, cx).detach();
        self.selection_changed(false, cx);
        self.watch();
        self.save_soon(cx);
        cx.notify();
    }
    pub fn go(&mut self, to: PathBuf, cx: &mut Context<Self>) {
        if self.tab_mut().history.go(to) {
            self.moved(None, cx);
        } else {
            self.load(self.active, cx).detach();
        }
    }
    pub fn back(&mut self, cx: &mut Context<Self>) {
        if let Some(left) = self.tab_mut().history.back() {
            let find = (left.parent() == Some(self.tab().history.at())).then(|| history::title(&left));
            self.moved(find, cx);
        }
    }
    pub fn forward(&mut self, cx: &mut Context<Self>) {
        if self.tab_mut().history.forward() {
            self.moved(None, cx);
        }
    }
    pub fn up(&mut self, cx: &mut Context<Self>) {
        let at = self.tab().history.at().to_path_buf();
        if let Some(parent) = at.parent() {
            self.tab_mut().history.go(parent.into());
            self.moved(Some(history::title(&at)), cx);
        }
    }

    // ---- tabs ----

    pub fn open_tab(&mut self, at: PathBuf, front: bool, cx: &mut Context<Self>) {
        let tab = Tab::new(self.next_id, at);
        self.next_id += 1;
        self.tabs.insert(self.active + 1, tab);
        if front {
            self.activate(self.active + 1, cx);
        } else {
            // Read already, so that it is there when it is wanted.
            self.load(self.active + 1, cx).detach();
            self.save_soon(cx);
            cx.notify();
        }
    }
    pub fn activate(&mut self, ix: usize, cx: &mut Context<Self>) {
        if ix >= self.tabs.len() {
            return;
        }
        self.active = ix;
        self.band = None;
        self.clicked = None;
        self.typed.clear();
        // Only the tab in front is watched, so another may be out of date.
        self.load(ix, cx).detach();
        self.selection_changed(false, cx);
        self.watch();
        self.save_soon(cx);
        cx.notify();
    }
    pub fn close_tab(&mut self, ix: usize, cx: &mut Context<Self>) {
        if ix >= self.tabs.len() {
            return;
        }
        if self.tabs.len() == 1 {
            if self.may_leave(cx) {
                cx.quit();
            }
            return;
        }
        let tab = self.tabs.remove(ix);
        self.closed.push(tab.history.at().into());
        if ix < self.active || self.active == self.tabs.len() {
            self.active -= 1;
        }
        self.activate(self.active, cx);
    }
    fn reopen(&mut self, cx: &mut Context<Self>) {
        if let Some(at) = self.closed.pop() {
            self.open_tab(at, true, cx);
        }
    }
    pub fn move_tab(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if from == to || from >= self.tabs.len() || to >= self.tabs.len() {
            return;
        }
        let front = self.tab().id;
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        self.active = self.tabs.iter().position(|t| t.id == front).unwrap_or(0);
        self.save_soon(cx);
        cx.notify();
    }

    // ---- the sidebar ----

    pub fn pins(&self) -> &[PathBuf] {
        self.settings.pins.as_deref().unwrap_or_default()
    }
    pub fn pin(&mut self, path: PathBuf, at: Option<usize>, cx: &mut Context<Self>) {
        let pins = self.settings.pins.get_or_insert_default();
        if !pins.contains(&path) {
            pins.insert(at.unwrap_or(pins.len()).min(pins.len()), path);
            self.save_soon(cx);
            cx.notify();
        }
    }
    pub fn unpin(&mut self, ix: usize, cx: &mut Context<Self>) {
        let pins = self.settings.pins.get_or_insert_default();
        if ix < pins.len() {
            pins.remove(ix);
            self.save_soon(cx);
            cx.notify();
        }
    }
    pub fn move_pin(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let pins = self.settings.pins.get_or_insert_default();
        if from < pins.len() && to < pins.len() {
            let pin = pins.remove(from);
            pins.insert(to, pin);
            self.save_soon(cx);
            cx.notify();
        }
    }
    fn set_drives(&mut self, roots: Vec<PathBuf>, all: bool, cx: &mut Context<Self>) -> Vec<PathBuf> {
        let ask: Vec<PathBuf> = roots.iter().filter(|r| all || !self.drives.iter().any(|(d, _)| d == *r)).cloned().collect();
        if roots.len() != self.drives.len() || roots.iter().zip(&self.drives).any(|(r, (d, _))| r != d) {
            let mut old = std::mem::take(&mut self.drives);
            self.drives = roots
                .into_iter()
                .map(|r| {
                    let known = old.iter_mut().find(|(d, _)| *d == r).and_then(|(_, d)| d.take());
                    (r, known)
                })
                .collect();
            cx.notify();
        }
        ask
    }
    fn set_drive(&mut self, root: PathBuf, drive: Option<Drive>, cx: &mut Context<Self>) {
        if let Some((_, slot)) = self.drives.iter_mut().find(|(r, _)| *r == root)
            && *slot != drive
        {
            *slot = drive;
            cx.notify();
        }
    }

    // ---- selecting and opening ----

    pub fn press(&mut self, ix: usize, event: &MouseDownEvent, cx: &mut Context<Self>) {
        let tab = &mut self.tabs[self.active];
        let entries = tab.entries.clone();
        let Some(entry) = entries.get(ix) else { return };
        self.banded = false;
        if event.click_count > 1 {
            return;
        }
        if event.modifiers.shift {
            tab.sel.extend(&entries, ix);
        } else if event.modifiers.secondary(cx) {
            tab.sel.toggle(&entry.name);
        } else if tab.sel.has(&entry.name) && tab.sel.len() > 1 {
            // This may be the start of dragging all of them. If not, `release` lets the others go.
        } else {
            tab.sel.only(&entry.name);
        }
        self.clicked = Some(entry.name.clone());
        self.typed.clear();
        self.selection_changed(true, cx);
        cx.notify();
    }
    pub fn release(&mut self, ix: usize, cx: &mut Context<Self>) {
        if self.banded {
            return;
        }
        let tab = &mut self.tabs[self.active];
        if let Some(entry) = tab.entries.get(ix)
            && tab.sel.len() > 1
        {
            tab.sel.only(&entry.name);
            self.selection_changed(true, cx);
            cx.notify();
        }
    }
    pub fn double_click(&mut self, cx: &mut Context<Self>) {
        let Some(name) = self.clicked.take() else { return };
        if let Some(ix) = self.tab().entries.iter().position(|e| e.name == name) {
            self.open(ix, cx);
        }
    }
    pub fn deselect(&mut self, cx: &mut Context<Self>) {
        if !self.tab().sel.is_empty() {
            self.tab_mut().sel.clear();
            self.selection_changed(true, cx);
            cx.notify();
        }
    }
    pub fn open(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(entry) = self.tab().entries.get(ix).cloned() else { return };
        let path = self.tab().shown.join(&entry.name);
        if entry.is_dir {
            self.go(path, cx);
            return;
        }
        cx.spawn(async move |this, cx| {
            let (tell, told) = async_channel::bounded(1);
            // Its own thread: a program may take its time to start, and Windows may ask questions first.
            std::thread::spawn(move || tell.try_send(platform::open(&path)));
            if let Ok(Err(why)) = told.recv().await {
                this.update(cx, |f, cx| f.say(why.into(), cx)).ok();
            }
        })
        .detach();
    }
    pub fn say(&mut self, what: SharedString, cx: &mut Context<Self>) {
        self.say_with(what, None, 4, cx);
    }
    pub fn say_with(&mut self, what: SharedString, undo: Option<(u64, &'static str)>, seconds: u64, cx: &mut Context<Self>) {
        self.toast = Some((what, undo));
        self.toast_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(seconds)).await;
            this.update(cx, |f, cx| {
                f.toast = None;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    // ---- drawing a box ----

    /// The mouse went down where nothing is dragged. It becomes a box only when the mouse moves.
    pub fn begin_band(&mut self, event: &MouseDownEvent, base: Vec<String>) {
        self.banded = false;
        let Some((bounds, offset)) = self.list_at() else { return };
        if event.click_count > 1 || !bounds.contains(&event.position) {
            return;
        }
        let from = event.position - bounds.origin - point(px(0.), offset);
        self.band = Some(Band {
            from: (from.x.into(), from.y.into()),
            start: event.position,
            at: event.position,
            base,
            drawn: false,
            touched: Vec::new(),
            roll: None,
        });
    }
    /// Where the list is, and how far it has moved up.
    fn list_at(&self) -> Option<(Bounds<Pixels>, Pixels)> {
        if self.tab().entries.is_empty() {
            return None;
        }
        let handle = self.tab().scroll.0.borrow().base_handle.clone();
        Some((handle.bounds(), handle.offset().y))
    }
    pub fn move_band(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(band) = &mut self.band else { return };
        if event.pressed_button != Some(MouseButton::Left) {
            self.end_band(cx);
            return;
        }
        band.at = event.position;
        let far = band.at - band.start;
        if !band.drawn && f32::from(far.x).abs().max(f32::from(far.y).abs()) < 5. {
            return;
        }
        if !band.drawn {
            band.drawn = true;
            // Keeps the list moving while the mouse waits past its edge.
            band.roll = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_millis(16)).await;
                    if !this.update(cx, |f, cx| f.roll(cx)).unwrap_or(false) {
                        break;
                    }
                }
            }));
        }
        self.touch(cx);
    }
    fn roll(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(band) = &self.band else { return false };
        let Some((bounds, offset)) = self.list_at() else { return true };
        let y = band.at.y;
        let past = if y < bounds.top() {
            y - bounds.top()
        } else if y > bounds.bottom() {
            y - bounds.bottom()
        } else {
            return true;
        };
        let handle = self.tab().scroll.0.borrow().base_handle.clone();
        let most = f32::from(handle.max_offset().y).abs();
        // The further out, the faster.
        let to = (f32::from(offset) - f32::from(past).clamp(-120., 120.) * 0.35).clamp(-most, 0.);
        if to != f32::from(offset) {
            handle.set_offset(point(px(0.), px(to)));
            self.touch(cx);
        }
        true
    }
    /// The corners of the box within the list.
    pub fn band_area(&self) -> Option<(Area, Bounds<Pixels>, Pixels)> {
        let band = self.band.as_ref().filter(|b| b.drawn)?;
        let (bounds, offset) = self.list_at()?;
        let at = band.at - bounds.origin - point(px(0.), offset);
        Some((Area::between(band.from, (at.x.into(), at.y.into())), bounds, offset))
    }
    fn touch(&mut self, cx: &mut Context<Self>) {
        let Some((area, bounds, _)) = self.band_area() else { return };
        let grid = crate::view::measures(self.settings.view, self.columns, bounds.size.width.into());
        let touched = band::touched(area, grid, self.tab().entries.len());
        cx.notify();
        let Some(band) = self.band.as_mut().filter(|b| b.touched != touched) else { return };
        let mut names = band.base.clone();
        band.touched = touched;
        let (tab, band) = (&mut self.tabs[self.active], self.band.as_ref().unwrap());
        names.extend(band.touched.iter().map(|i| tab.entries[*i].name.clone()));
        tab.sel.set(names);
    }
    pub fn end_band(&mut self, cx: &mut Context<Self>) {
        let Some(band) = self.band.take() else { return };
        if band.drawn {
            self.banded = true;
            self.clicked = None;
            // The preview waited, because its panel moves everything.
            self.selection_changed(true, cx);
            cx.notify();
        }
    }

    pub fn reveal(&mut self) {
        let tab = self.tab();
        if let Some(ix) = tab.sel.cursor(&tab.entries) {
            let row = if self.settings.view == View::Grid { ix / self.columns.max(1) } else { ix };
            tab.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        }
    }
    fn step(&mut self, by: isize, extend: bool, cx: &mut Context<Self>) {
        let tab = self.tab();
        let last = tab.entries.len() as isize - 1;
        if last < 0 {
            return;
        }
        let to = match tab.sel.cursor(&tab.entries) {
            Some(at) => (at as isize).saturating_add(by).clamp(0, last),
            None if by == isize::MAX => last,
            None => 0,
        };
        self.stand_on(to as usize, extend, cx);
    }
    fn stand_on(&mut self, ix: usize, extend: bool, cx: &mut Context<Self>) {
        let tab = &mut self.tabs[self.active];
        let entries = tab.entries.clone();
        if extend {
            tab.sel.extend(&entries, ix);
        } else {
            tab.sel.only(&entries[ix].name);
        }
        self.reveal();
        self.selection_changed(false, cx);
        cx.notify();
    }
    fn page(&self) -> isize {
        let state = self.tab().scroll.0.borrow();
        let high = state.base_handle.bounds().size.height;
        let row = state.last_item_size.map_or(px(38.), |s| s.item.height);
        let rows = ((high / row.max(px(1.))) as isize - 1).max(1);
        if self.settings.view == View::Grid { rows * self.columns.max(1) as isize } else { rows }
    }

    // ---- the preview panel ----

    fn wanted(&self) -> Option<(Key, Entry)> {
        if !self.settings.preview {
            return None;
        }
        let tab = self.tab();
        let entry = tab.sel.single(&tab.entries).filter(|e| !e.is_dir)?;
        kind::preview_of(&entry.name)?;
        Some(((tab.shown.join(&entry.name), entry.modified), entry.clone()))
    }
    pub fn selection_changed(&mut self, mouse: bool, cx: &mut Context<Self>) {
        if self.band.as_ref().is_some_and(|b| b.drawn) {
            return;
        }
        let wanted = self.wanted();
        if self.panel.as_ref().map(|p| &p.key) == wanted.as_ref().map(|w| &w.0) {
            self.panel_task = None;
            return;
        }
        if mouse && self.panel.is_some() != wanted.is_some() {
            self.panel_task = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(PANEL_WAIT).await;
                this.update(cx, |f, cx| {
                    let wanted = f.wanted();
                    f.fill_panel(wanted, cx);
                })
                .ok();
            }));
        } else {
            self.fill_panel(wanted, cx);
        }
    }
    fn fill_panel(&mut self, wanted: Option<(Key, Entry)>, cx: &mut Context<Self>) {
        self.panel_task = None;
        if let Some(Panel { content: Content::Image(old), .. }) = self.panel.take() {
            free(old, cx);
        }
        cx.notify();
        let Some((key, entry)) = wanted else { return };
        let path = key.0.clone();
        let how = kind::preview_of(&entry.name);
        let svg = kind::extension(&entry.name).as_deref() == Some("svg");
        self.panel = Some(Panel { key, entry, content: if svg { Content::Svg(path.clone()) } else { Content::Loading }, pixels: None });
        if svg {
            return;
        }
        // Dropped, and with it forgotten, as soon as something else is selected.
        self.panel_task = Some(cx.spawn(async move |this, cx| {
            let (content, pixels) = cx
                .background_spawn(async move {
                    match how {
                        Some(Preview::Image) => match media::picture(&path, 1000) {
                            Some(p) => (Content::Image(p.image), Some((p.width, p.height))),
                            None => (Content::Failed, None),
                        },
                        _ => (media::text(&path).map_or(Content::Failed, |t| Content::Text(t.into())), None),
                    }
                })
                .await;
            this.update(cx, |f, cx| {
                if let Some(panel) = &mut f.panel {
                    panel.content = content;
                    panel.pixels = pixels;
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    // ---- thumbnails ----

    pub fn thumb(&mut self, folder: &Path, entry: &Entry, cx: &mut Context<Self>) -> Option<Arc<RenderImage>> {
        if entry.is_dir || kind::preview_of(&entry.name) != Some(Preview::Image) || entry.name.to_lowercase().ends_with(".svg") {
            return None;
        }
        let image = self.thumbs.get(&(folder.join(&entry.name), entry.modified));
        if image.is_none() {
            self.make_thumbs(cx);
        }
        image
    }
    fn make_thumbs(&mut self, cx: &mut Context<Self>) {
        while let Some(key) = self.thumbs.next() {
            cx.spawn(async move |this, cx| {
                let path = key.0.clone();
                let made = cx.background_spawn(async move { media::picture(&path, media::THUMB) }).await;
                this.update(cx, |f, cx| {
                    for old in f.thumbs.done(key, made.map(|p| p.image)) {
                        free(old, cx);
                    }
                    f.make_thumbs(cx);
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
    }

    // ---- settings ----

    pub fn change(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Settings)) {
        let before = (self.settings.order, self.settings.show_hidden, self.settings.view);
        change(&mut self.settings);
        let after = (self.settings.order, self.settings.show_hidden, self.settings.view);
        if (before.0, before.1) != (after.0, after.1) {
            self.arrange(cx);
        }
        if before.2 != after.2 {
            // The offset of a list means nothing in a grid.
            self.tab_mut().scroll = UniformListScrollHandle::new();
            self.reveal();
        }
        self.selection_changed(false, cx);
        self.save_soon(cx);
        cx.notify();
    }
    pub fn sort(&mut self, by: SortBy, cx: &mut Context<Self>) {
        self.change(cx, |s| s.order = s.order.clicked(by));
    }
    fn collect(&mut self) {
        self.settings.tabs = self.tabs.iter().map(|t| t.history.at().to_path_buf()).collect();
        self.settings.active_tab = self.active;
    }
    fn save_soon(&mut self, cx: &mut Context<Self>) {
        self.save_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            let Ok((file, settings)) = this.update(cx, |f, _| {
                f.collect();
                (f.file.clone(), f.settings.clone())
            }) else {
                return;
            };
            let _ = cx.background_spawn(async move { settings::save(&file, &settings) }).await;
        }));
    }
    fn save_now(&mut self) {
        self.collect();
        let _ = settings::save(&self.file, &self.settings);
    }

    // ---- keys ----

    pub fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &event.keystroke;
        let m = k.modifiers;
        let key = k.key.as_str();
        // What is typed there is not for the list.
        if self.rename.is_some() || self.path.is_some() {
            return;
        }
        if self.confirm.is_some() || self.menu.is_some() {
            self.overlay_key(key, window, cx);
            cx.stop_propagation();
            return;
        }
        if self.settings_open {
            if key == "escape" || (m.control && key == ",") {
                self.settings_open = false;
                cx.notify();
            }
            cx.stop_propagation();
            return;
        }
        let grid = self.settings.view == View::Grid;
        let across = if grid { self.columns.max(1) as isize } else { 1 };
        let plain = !m.control && !m.alt && !m.platform;
        let mut known = true;
        match key {
            "tab" if m.control && m.shift => self.activate((self.active + self.tabs.len() - 1) % self.tabs.len(), cx),
            "tab" if m.control => self.activate((self.active + 1) % self.tabs.len(), cx),
            "t" if m.control && m.shift => self.reopen(cx),
            "t" if m.control => self.open_tab(self.home.clone(), true, cx),
            "w" | "f4" if m.control && !m.alt => self.close_tab(self.active, cx),
            "a" if m.control => {
                let tab = &mut self.tabs[self.active];
                tab.sel.all(&tab.entries);
                self.selection_changed(false, cx);
                cx.notify();
            }
            "c" if m.control && m.shift => self.act(Act::CopyPath, window, cx),
            "c" if m.control => self.act(Act::Copy, window, cx),
            "x" if m.control => self.act(Act::Cut, window, cx),
            "v" if m.control => self.act(Act::Paste, window, cx),
            "z" if m.control => self.act(Act::Undo, window, cx),
            "n" if m.control && m.shift => self.act(Act::NewFolder, window, cx),
            "l" if m.control => self.act(Act::TypePath, window, cx),
            "d" if m.alt => self.act(Act::TypePath, window, cx),
            "f4" if plain => self.act(Act::TypePath, window, cx),
            "f2" if plain => self.act(Act::Rename, window, cx),
            "delete" if m.shift => self.act(Act::Erase, window, cx),
            "delete" => self.act(Act::Delete, window, cx),
            "enter" if m.alt => self.act(Act::Properties, window, cx),
            "menu" => self.menu_by_key(window, cx),
            "f10" if m.shift => self.menu_by_key(window, cx),
            "h" if m.control => self.change(cx, |s| s.show_hidden = !s.show_hidden),
            "," if m.control => {
                self.settings_open = true;
                cx.notify();
            }
            "p" if m.alt => self.change(cx, |s| s.preview = !s.preview),
            "left" if m.alt => self.back(cx),
            "right" if m.alt => self.forward(cx),
            "up" if m.alt => self.up(cx),
            "backspace" if plain => self.back(cx),
            "f5" => self.load(self.active, cx).detach(),
            "r" if m.control => self.load(self.active, cx).detach(),
            "f11" => window.toggle_fullscreen(),
            "enter" if m.control => {
                if let Some(at) = self.folder_under_cursor() {
                    self.open_tab(at, true, cx);
                }
            }
            "enter" if plain => {
                let tab = self.tab();
                if let Some(ix) = tab.sel.cursor(&tab.entries).filter(|_| !tab.sel.is_empty()) {
                    self.open(ix, cx);
                }
            }
            "escape" => self.deselect(cx),
            "down" if plain => self.step(across, m.shift, cx),
            "up" if plain => self.step(-across, m.shift, cx),
            "right" if plain && grid => self.step(1, m.shift, cx),
            "left" if plain && grid => self.step(-1, m.shift, cx),
            "pagedown" if plain => self.step(self.page(), m.shift, cx),
            "pageup" if plain => self.step(-self.page(), m.shift, cx),
            "home" if plain => self.step(-isize::MAX, m.shift, cx),
            "end" if plain => self.step(isize::MAX, m.shift, cx),
            _ if m.control && !m.alt => match digit(key) {
                // Like a browser: 9 is the last one, however many there are.
                Some(9) => self.activate(self.tabs.len() - 1, cx),
                Some(n) => self.activate(n - 1, cx),
                None => known = false,
            },
            _ => known = !m.control && !m.platform && self.type_ahead(k.key_char.as_deref(), cx),
        }
        if known {
            cx.stop_propagation();
        }
    }
    fn folder_under_cursor(&self) -> Option<PathBuf> {
        let tab = self.tab();
        let entry = &tab.entries[tab.sel.cursor(&tab.entries)?];
        entry.is_dir.then(|| tab.shown.join(&entry.name))
    }
    fn type_ahead(&mut self, typed: Option<&str>, cx: &mut Context<Self>) -> bool {
        let Some(typed) = typed.filter(|t| !t.chars().any(char::is_control)) else { return false };
        if self.typed_at.elapsed() > TYPING {
            self.typed.clear();
        }
        if self.typed.is_empty() && typed == " " {
            return false;
        }
        self.typed.push_str(typed);
        self.typed_at = Instant::now();
        let tab = self.tab();
        if let Some(ix) = listing::jump(&tab.entries, &self.typed, tab.sel.cursor(&tab.entries)) {
            self.stand_on(ix, false, cx);
        }
        true
    }
}

/// The number on a key. On Belgian and French keyboards the digits need Shift, so there the key
/// says what it types without.
fn digit(key: &str) -> Option<usize> {
    const AZERTY: [&str; 9] = ["&", "é", "\"", "'", "(", "§", "è", "!", "ç"];
    const FRENCH: [&str; 9] = ["&", "é", "\"", "'", "(", "-", "è", "_", "ç"];
    let n = key.parse::<usize>().ok().filter(|n| (1..=9).contains(n));
    n.or_else(|| AZERTY.iter().position(|k| *k == key).or_else(|| FRENCH.iter().position(|k| *k == key)).map(|i| i + 1))
}

/// Takes a picture off the graphics card. Later, because the window may be busy right now.
fn free(image: Arc<RenderImage>, cx: &mut Context<Flow>) {
    cx.defer(move |cx| cx.drop_image(image, None));
}

/// The window as Windows knows it. Zero elsewhere.
fn native(window: &Window) -> isize {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
        _ => 0,
    }
}
