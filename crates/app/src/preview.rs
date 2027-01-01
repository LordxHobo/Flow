//! The preview, in the panel beside the files and large over them: what it holds and how it looks.
use crate::app::{Flow, free};
use crate::media::{self, Key};
use crate::show::{self, Facts, Order, Pdf, Player};
use crate::theme::{self as t, c};
use crate::view::{EDGE, GAP, PANEL, button, icon, icon_of, pill, small, tip};
use flow_core::format;
use flow_core::kind::{self, Preview, type_label};
use flow_core::listing::Entry;
use gpui::prelude::FluentBuilder as _;
use gpui::*;
use std::cell::Cell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

/// The panel moves everything beside it, so with the mouse it waits until this cannot be the first
/// half of a double click.
const PANEL_WAIT: Duration = Duration::from_millis(280);
/// Room for content in the panel.
const INNER: f32 = PANEL - 24.;
const TOP: f32 = 44.;
const HEAD: f32 = 54.;
/// Pictures are read no larger than this.
const SIDE: u32 = 1000;
const SIDE_LARGE: u32 = 2800;
/// A video is drawn no larger than this; the card stretches the rest.
const FILM: (u32, u32) = (1920, 1200);
const PAGES_KEPT: usize = 14;
const SKIP: f64 = 5.;

pub struct Panel {
    key: Key,
    entry: Entry,
    content: Content,
    /// Of the picture or the video itself.
    pixels: Option<(u32, u32)>,
    facts: Facts,
    /// Pictures: read for the large view.
    fine: bool,
    /// One way down for texts.
    scroll: ScrollHandle,
    more: Option<Task<()>>,
}

enum Content {
    Loading,
    Image(Arc<RenderImage>),
    Svg(PathBuf),
    Text(SharedString),
    Book(Book),
    Film(Film),
    /// Nothing of it can be shown but what it is.
    Plain,
    Failed(&'static str),
}

struct Book {
    pdf: Arc<Pdf>,
    list: ListState,
    /// How wide each was drawn, and the page.
    pages: HashMap<usize, (u32, Arc<RenderImage>)>,
    wanted: Vec<(usize, u32)>,
    drawing: Option<Task<()>>,
    /// How wide they are on screen.
    wide: f32,
}

struct Film {
    sound: bool,
    player: Option<(Player, Task<()>)>,
    picture: Option<Arc<RenderImage>>,
    now: f64,
    long: f64,
    playing: bool,
    failed: bool,
    deaf: bool,
    fit: (u32, u32),
    bar: Rc<Cell<Bounds<Pixels>>>,
    loud: Rc<Cell<Bounds<Pixels>>>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Pull {
    Place,
    Volume,
}

fn part(at: Point<Pixels>, of: Bounds<Pixels>) -> f64 {
    f64::from((at.x - of.left()) / of.size.width.max(px(1.))).clamp(0., 1.)
}

impl Flow {
    // ---- what is shown ----

    /// Whether the panel stands beside the files.
    pub fn beside(&self) -> bool {
        self.settings.preview && self.roomy && self.panel.as_ref().is_some_and(|p| !matches!(p.content, Content::Plain))
    }
    fn wanted(&self) -> Option<(Key, Entry)> {
        if !self.large && !(self.settings.preview && self.roomy) {
            return None;
        }
        let tab = self.tab();
        let entry = tab.sel.single(&tab.entries)?;
        if !self.large && (entry.is_dir || kind::preview_of(&entry.name).is_none()) {
            return None;
        }
        Some(((tab.shown.join(&entry.name), entry.modified), entry.clone()))
    }
    pub fn selection_changed(&mut self, mouse: bool, cx: &mut Context<Self>) {
        if self.band.as_ref().is_some_and(|b| b.drawn) {
            return;
        }
        let wanted = self.wanted();
        if self.large && wanted.is_none() {
            self.large = false;
            cx.notify();
            return self.selection_changed(mouse, cx);
        }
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
        self.pull = None;
        match self.panel.take().map(|p| p.content) {
            Some(Content::Image(old)) | Some(Content::Film(Film { picture: Some(old), .. })) => free(old, cx),
            Some(Content::Book(book)) => book.pages.into_values().for_each(|p| free(p.1, cx)),
            _ => {}
        }
        cx.notify();
        let Some((key, entry)) = wanted else { return };
        let path = key.0.clone();
        let how = if entry.is_dir { None } else { kind::preview_of(&entry.name) };
        let fine = self.large;
        let content = match how {
            None if entry.kind == kind::Kind::App => Content::Loading,
            None => Content::Plain,
            Some(Preview::Image) if kind::extension(&entry.name).as_deref() == Some("svg") => Content::Svg(path.clone()),
            Some(Preview::Video | Preview::Audio) => Content::Film(Film {
                sound: how == Some(Preview::Audio),
                player: None,
                picture: None,
                now: 0.,
                long: 0.,
                playing: false,
                failed: false,
                deaf: false,
                fit: (0, 0),
                bar: Rc::default(),
                loud: Rc::default(),
            }),
            _ => Content::Loading,
        };
        let done = matches!(content, Content::Plain | Content::Svg(_));
        self.panel =
            Some(Panel { key, entry, content, pixels: None, facts: Facts::default(), fine, scroll: ScrollHandle::new(), more: None });
        if done {
            return;
        }
        // Dropped, and with it forgotten, as soon as something else is selected.
        self.panel_task = Some(cx.spawn(async move |this, cx| {
            let back = cx.background_executor().clone();
            match how {
                Some(Preview::Video | Preview::Audio) => {
                    let known = {
                        let path = path.clone();
                        back.spawn(async move { show::facts(&path) }).await
                    };
                    let on = this.update(cx, |f, cx| {
                        if let Some(Panel { content: Content::Film(film), facts, pixels, .. }) = &mut f.panel {
                            film.long = known.seconds.unwrap_or(0.);
                            *pixels = known.pixels;
                            *facts = known;
                            cx.notify();
                        }
                    });
                    if on.is_err() {
                        return;
                    }
                    let still = back.spawn(async move { show::thumb(&path, SIDE).and_then(media::drawn) }).await;
                    this.update(cx, |f, cx| {
                        if let Some(Panel { content: Content::Film(film), .. }) = &mut f.panel
                            && film.picture.is_none()
                        {
                            film.picture = still.map(|p| p.image);
                            cx.notify();
                        }
                    })
                    .ok();
                }
                _ => {
                    let found = back.spawn(async move { read(how, path, fine) }).await;
                    this.update(cx, |f, cx| {
                        if let Some(panel) = &mut f.panel {
                            (panel.content, panel.pixels) = found.content();
                            cx.notify();
                        }
                    })
                    .ok();
                }
            }
        }));
    }

    // ---- large ----

    /// Large, or back beside the files.
    pub fn enlarge(&mut self, cx: &mut Context<Self>) {
        self.large = !self.large;
        if self.large {
            // Of several, the one that the keys stand on.
            let tab = &mut self.tabs[self.active];
            match tab.sel.cursor(&tab.entries).filter(|_| !tab.sel.is_empty()) {
                Some(ix) if tab.sel.single(&tab.entries).is_none() => {
                    let name = tab.entries[ix].name.clone();
                    tab.sel.only(&name);
                }
                Some(_) => {}
                None => {
                    self.large = false;
                    return;
                }
            }
        }
        self.selection_changed(false, cx);
        if self.large {
            self.refine(cx);
        }
        cx.notify();
    }
    /// A picture that was read for the panel is too coarse when it is large.
    fn refine(&mut self, cx: &mut Context<Self>) {
        let Some(panel) = self.panel.as_mut().filter(|p| !p.fine) else { return };
        let Content::Image(_) = panel.content else { return };
        panel.fine = true;
        if panel.pixels.is_some_and(|(w, h)| w.max(h) <= SIDE) {
            return;
        }
        let path = panel.key.0.clone();
        panel.more = Some(cx.spawn(async move |this, cx| {
            let made = cx.background_spawn(async move { media::picture(&path, SIDE_LARGE) }).await;
            this.update(cx, |f, cx| {
                if let (Some(Panel { content: Content::Image(image), .. }), Some(made)) = (&mut f.panel, made) {
                    free(std::mem::replace(image, made.image), cx);
                    cx.notify();
                }
            })
            .ok();
        }));
    }
    pub fn large_key(&mut self, key: &str, m: Modifiers, cx: &mut Context<Self>) {
        if m.control || m.alt || m.platform {
            return;
        }
        let scrolls = matches!(self.panel.as_ref().map(|p| &p.content), Some(Content::Book(_) | Content::Text(_)));
        match key {
            "space" | "escape" => self.enlarge(cx),
            "enter" => {
                let tab = self.tab();
                let at = tab.sel.cursor(&tab.entries);
                self.enlarge(cx);
                if let Some(ix) = at {
                    self.open(ix, cx);
                }
            }
            "left" if m.shift => self.skip(-SKIP, cx),
            "right" if m.shift => self.skip(SKIP, cx),
            "p" | "k" => self.play_or_pause(cx),
            "m" => self.mute(cx),
            "up" if scrolls => self.scroll_by(-60., cx),
            "down" if scrolls => self.scroll_by(60., cx),
            "pageup" if scrolls => self.scroll_by(-500., cx),
            "pagedown" if scrolls => self.scroll_by(500., cx),
            "left" | "up" | "pageup" => self.step(-1, false, cx),
            "right" | "down" | "pagedown" => self.step(1, false, cx),
            "home" => self.step(-isize::MAX, false, cx),
            "end" => self.step(isize::MAX, false, cx),
            _ => {}
        }
    }
    fn scroll_by(&mut self, by: f32, cx: &mut Context<Self>) {
        let Some(panel) = &mut self.panel else { return };
        match &panel.content {
            Content::Book(book) => {
                book.list.scroll_by(px(by));
            }
            _ => {
                let most = panel.scroll.max_offset().y.abs();
                let to = (panel.scroll.offset().y - px(by)).clamp(-most, px(0.));
                panel.scroll.set_offset(point(px(0.), to));
            }
        }
        cx.notify();
    }

    // ---- playing ----

    fn film(&mut self) -> Option<&mut Film> {
        match &mut self.panel.as_mut()?.content {
            Content::Film(film) => Some(film),
            _ => None,
        }
    }
    fn player(&mut self, cx: &mut Context<Self>) -> Option<&mut Film> {
        let volume = if self.settings.muted { 0. } else { self.settings.volume as f64 };
        let path = self.panel.as_ref()?.key.0.clone();
        let film = self.film()?;
        if film.player.is_none() && !film.failed {
            let (player, woken) = Player::new(path, film.sound, volume);
            if film.fit.0 > 0 {
                player.tell(Order::Fit(film.fit.0, film.fit.1));
            }
            let task = cx.spawn(async move |this, cx| {
                while woken.recv().await.is_ok() {
                    if this.update(cx, |f, cx| f.heard(cx)).is_err() {
                        break;
                    }
                }
            });
            film.player = Some((player, task));
        }
        Some(film)
    }
    /// The player has something new.
    fn heard(&mut self, cx: &mut Context<Self>) {
        let pulled = self.pull == Some(Pull::Place);
        let Some(film) = self.film() else { return };
        let Some((player, _)) = &film.player else { return };
        let frame = {
            let mut state = player.state();
            if !pulled {
                film.now = state.now;
            }
            if state.long > 0. {
                film.long = state.long;
            }
            film.playing = state.playing;
            (film.failed, film.deaf) = (state.failed, state.deaf);
            state.frame.take()
        };
        if film.failed {
            film.player = None;
        }
        if let Some(frame) = frame.and_then(media::drawn)
            && let Some(old) = film.picture.replace(frame.image)
        {
            free(old, cx);
        }
        cx.notify();
    }
    fn play_or_pause(&mut self, cx: &mut Context<Self>) {
        let Some(film) = self.player(cx) else { return };
        film.playing = !film.playing && !film.failed;
        if let Some((player, _)) = &film.player {
            player.tell(Order::Play(film.playing));
        }
        cx.notify();
    }
    fn skip(&mut self, by: f64, cx: &mut Context<Self>) {
        if let Some(to) = self.film().map(|f| f.now + by) {
            self.seek(to, cx);
        }
    }
    fn seek(&mut self, to: f64, cx: &mut Context<Self>) {
        let Some(film) = self.player(cx).filter(|f| f.long > 0.) else { return };
        film.now = to.clamp(0., film.long);
        if let Some((player, _)) = &film.player {
            player.tell(Order::Seek(film.now));
        }
        cx.notify();
    }
    fn mute(&mut self, cx: &mut Context<Self>) {
        self.settings.muted = !self.settings.muted;
        if !self.settings.muted && self.settings.volume < 0.02 {
            self.settings.volume = 0.5;
        }
        self.say_volume(cx);
    }
    fn say_volume(&mut self, cx: &mut Context<Self>) {
        let volume = if self.settings.muted { 0. } else { self.settings.volume as f64 };
        if let Some((player, _)) = self.film().and_then(|f| f.player.as_ref()) {
            player.tell(Order::Volume(volume));
        }
        self.save_soon(cx);
        cx.notify();
    }
    fn pull_to(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some((bar, loud, long)) = self.film().map(|f| (f.bar.get(), f.loud.get(), f.long)) else { return };
        match self.pull {
            Some(Pull::Place) => self.seek(part(at, bar) * long, cx),
            Some(Pull::Volume) => {
                self.settings.volume = part(at, loud) as f32;
                self.settings.muted = self.settings.volume < 0.02;
                self.say_volume(cx);
            }
            None => {}
        }
    }
    pub fn move_pull(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.pull.is_none() {
            return;
        }
        // Let go outside the window.
        if e.pressed_button != Some(MouseButton::Left) {
            return self.end_pull(cx);
        }
        self.pull_to(e.position, cx);
    }
    pub fn end_pull(&mut self, cx: &mut Context<Self>) {
        if self.pull.take().is_some() {
            cx.notify();
        }
    }

    // ---- pages ----

    fn drawn_page(&mut self, ix: usize, scale: f32, cx: &mut Context<Self>) -> Option<(Arc<RenderImage>, f32, f32)> {
        let Some(Panel { content: Content::Book(book), .. }) = &mut self.panel else { return None };
        let (w, h) = *book.pdf.sizes.get(ix)?;
        let (wide, high) = (book.wide, (book.wide * h / w).round());
        let pixels = (wide * scale).round() as u32;
        let have = book.pages.get(&ix);
        if have.is_none_or(|p| p.0 != pixels) && !book.wanted.contains(&(ix, pixels)) {
            book.wanted.push((ix, pixels));
            // What was scrolled past in the meantime need not be drawn.
            if book.wanted.len() > 5 {
                book.wanted.remove(0);
            }
            if book.drawing.is_none() {
                self.draw_pages(cx);
            }
        }
        let Some(Panel { content: Content::Book(book), .. }) = &self.panel else { return None };
        book.pages.get(&ix).map(|p| (p.1.clone(), wide, high))
    }
    fn draw_pages(&mut self, cx: &mut Context<Self>) {
        let Some(Panel { content: Content::Book(book), .. }) = &mut self.panel else { return };
        let Some((ix, width)) = book.wanted.pop() else {
            book.drawing = None;
            return;
        };
        let pdf = book.pdf.clone();
        book.drawing = Some(cx.spawn(async move |this, cx| {
            let made = cx.background_spawn(async move { pdf.page(ix, width).and_then(media::drawn) }).await;
            this.update(cx, |f, cx| {
                let Some(Panel { content: Content::Book(book), .. }) = &mut f.panel else { return };
                if let Some(made) = made
                    && let Some((_, old)) = book.pages.insert(ix, (width, made.image))
                {
                    free(old, cx);
                }
                // The furthest away goes first.
                while book.pages.len() > PAGES_KEPT {
                    let Some(far) = book.pages.keys().copied().max_by_key(|p| p.abs_diff(ix)) else { break };
                    if let Some((_, old)) = book.pages.remove(&far) {
                        free(old, cx);
                    }
                }
                // Only now: setting it drops this very task, which has nothing more to do.
                f.draw_pages(cx);
                cx.notify();
            })
            .ok();
        }));
    }

    // ---- how it looks ----

    pub fn panel_beside(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let empty = pill().w(px(PANEL)).flex_none();
        // The same things cannot be in two places.
        if self.large {
            return empty.into_any_element();
        }
        let high = self.high(window);
        let content = self.content(INNER, high, false, window, cx);
        let Some(panel) = &self.panel else { return empty.into_any_element() };
        let e = &panel.entry;
        empty
            .p(px(11.))
            .flex()
            .flex_col()
            .gap(px(16.))
            .overflow_hidden()
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .min_h_0()
                    .when(self.fills(), |d| d.flex_1())
                    .child(content)
                    .children(self.controls(false, cx)),
            )
            .child(
                div()
                    .px(px(6.))
                    .flex_none()
                    .flex()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(5.))
                            .child(
                                div()
                                    .text_size(px(16.))
                                    .line_height(px(21.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .line_clamp(3)
                                    .child(e.name.clone()),
                            )
                            .child(div().text_color(c(t::GREY)).child(type_label(&e.name, e.is_dir))),
                    )
                    .child(
                        button("enlarge", "large", "Show it large", true)
                            .tooltip(tip("Show it large  ·  Space"))
                            .on_click(cx.listener(|f, _, _, cx| f.enlarge(cx))),
                    ),
            )
            .child(div().px(px(6.)).pb(px(6.)).flex_none().flex().flex_col().gap(px(9.)).children(panel.about().into_iter().map(
                |(k, v)| {
                    div()
                        .flex()
                        .justify_between()
                        .gap(px(16.))
                        .child(div().text_color(c(t::GREY)).child(k))
                        .child(div().min_w_0().truncate().child(v))
                },
            )))
            .into_any_element()
    }
    /// What takes all the height it can get.
    fn fills(&self) -> bool {
        matches!(self.panel.as_ref().map(|p| &p.content), Some(Content::Text(_) | Content::Book(_)))
    }
    /// How high a picture in the panel may be.
    fn high(&self, window: &Window) -> f32 {
        (f32::from(window.viewport_size().height) - 420.).clamp(120., 380.)
    }

    pub fn panel_large(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let size = window.viewport_size();
        let film = self.film().is_some_and(|f| !f.failed);
        let wide = f32::from(size.width) - 2. * EDGE - 2. - 2. * 56.;
        let high = f32::from(size.height) - 2. * EDGE - TOP - GAP - 2. - HEAD - if film { 62. } else { 18. };
        let content = self.content(wide, high, true, window, cx);
        let Some(panel) = &self.panel else { return div().into_any_element() };
        let about = std::iter::once(type_label(&panel.entry.name, panel.entry.is_dir))
            .chain(panel.about().into_iter().filter(|(k, _)| !matches!(*k, "Modified" | "Title" | "Artist")).map(|(k, v)| match k {
                "Pages" if v == "1" => "1 page".into(),
                "Pages" => format!("{v} pages"),
                _ => v,
            }))
            .collect::<Vec<_>>()
            .join("  ·  ");
        let tab = self.tab();
        let (at, last) = (tab.sel.cursor(&tab.entries).unwrap_or(0), tab.entries.len().saturating_sub(1));
        let side = |id: &'static str, name: &'static str, label: &'static str, on: bool| {
            div().w(px(56.)).h_full().flex_none().flex().items_center().justify_center().child(button(id, name, label, on))
        };
        pill()
            .id("large")
            .role(Role::Dialog)
            .aria_label("Preview")
            .absolute()
            .top(px(EDGE + TOP + GAP))
            .left(px(EDGE))
            .right(px(EDGE))
            .bottom(px(EDGE))
            .occlude()
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(
                div()
                    .h(px(HEAD))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .pl(px(22.))
                    .pr(px(10.))
                    .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).min_w_0().truncate().child(panel.entry.name.clone()))
                    .child(div().text_color(c(t::GREY)).flex_none().child(about))
                    .child(div().flex_1())
                    .child(small("open", "Open").on_click(cx.listener(|f, _, _, cx| f.large_key("enter", Modifiers::default(), cx))))
                    .child(
                        button("shrink", "close", "Close", true)
                            .tooltip(tip("Close  ·  Space"))
                            .on_click(cx.listener(|f, _, _, cx| f.enlarge(cx))),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(
                        side("before", "back", "Previous", at > 0)
                            .id("before-side")
                            .on_click(cx.listener(|f, _, _, cx| f.step(-1, false, cx))),
                    )
                    .child(div().relative().w(px(wide)).h_full().flex().items_center().justify_center().child(content))
                    .child(
                        side("after", "forward", "Next", at < last)
                            .id("after-side")
                            .on_click(cx.listener(|f, _, _, cx| f.step(1, false, cx))),
                    ),
            )
            .child(div().h(px(if film { 62. } else { 18. })).flex_none().px(px(56.)).pt(px(8.)).children(self.controls(true, cx)))
            .into_any_element()
    }

    /// The thing itself, within so much room.
    fn content(&mut self, wide: f32, high: f32, large: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let scale = window.scale_factor();
        let Some(panel) = &mut self.panel else { return div().into_any_element() };
        let (name, color) = icon_of(&panel.entry);
        let frame = || div().w_full().rounded(px(14.)).overflow_hidden().when(!large, |d| d.bg(c(t::TILE)).flex_none());
        // In the panel as high as the picture needs, within reason.
        let box_for = |(w, h): (f32, f32)| if large { (wide, high) } else { (wide, (wide * h / w.max(1.)).clamp(120_f32.min(high), high)) };
        let note = |what: &'static str| {
            frame()
                .h(px(if large { high } else { 214_f32.min(high) }))
                .flex()
                .flex_col()
                .gap(px(if large { 20. } else { 12. }))
                .items_center()
                .justify_center()
                .child(icon(name, if large { 88. } else { 48. }, color))
                .when(!what.is_empty(), |d| d.child(div().text_color(c(t::GREY)).text_center().px(px(20.)).child(what)))
                .into_any_element()
        };
        match &mut panel.content {
            Content::Image(image) => {
                let size = image.size(0);
                let (w, h) = (size.width.0 as f32, size.height.0 as f32);
                let (bw, bh) = box_for((w, h));
                // Never larger than it is, or it would only be blurred.
                let by = (bw / w).min(bh / h).min(if large { 1. / scale } else { f32::MAX });
                frame()
                    .h(px(bh))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        img(image.clone())
                            .w(px(w * by))
                            .h(px(h * by))
                            .rounded(px(if large { 8. } else { 14. }))
                            .object_fit(ObjectFit::Contain),
                    )
                    .into_any_element()
            }
            Content::Svg(path) => {
                let side = if large { wide.min(high).min(640.) } else { 214_f32.min(high) };
                frame()
                    .h(px(if large { high } else { side }))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(img(path.clone()).w(px(if large { side } else { wide })).h(px(side)).object_fit(ObjectFit::Contain))
                    .into_any_element()
            }
            Content::Text(text) => frame()
                .id("text")
                .bg(c(t::TILE))
                .when(large, |d| d.max_w(px(1000.)).h(px(high)))
                .when(!large, |d| d.flex_1().min_h(px(120.)))
                .overflow_y_scroll()
                .track_scroll(&panel.scroll)
                .p(px(if large { 24. } else { 14. }))
                .font_family(if cfg!(windows) { "Consolas" } else { "monospace" })
                .text_size(px(if large { 13.5 } else { 12. }))
                .line_height(px(if large { 21. } else { 18. }))
                .text_color(c(t::SOFT))
                .child(if text.is_empty() { "This file is empty".into() } else { text.clone() })
                .into_any_element(),
            Content::Book(book) => {
                let page = if large { (wide - 80.).min(900.) } else { wide };
                if book.wide != page {
                    book.wide = page;
                    book.list.remeasure();
                }
                let count = book.pdf.sizes.len();
                // The one in the middle counts, not the last bit of the one before it.
                let (top, view) = (book.list.logical_scroll_top().item_ix, book.list.viewport_bounds());
                let below = (top + 1..count).take_while(|i| book.list.bounds_for_item(*i).is_some_and(|b| b.top() < view.center().y));
                let at = below.last().unwrap_or(top) + 1;
                let pages = list(
                    book.list.clone(),
                    cx.processor(move |f, ix: usize, _, cx| {
                        let (w, h) = f.sheet(ix);
                        let drawn = f.drawn_page(ix, scale, cx);
                        div()
                            .w_full()
                            .pb(px(8.))
                            .flex()
                            .justify_center()
                            .child(
                                div()
                                    .w(px(w))
                                    .h(px(h))
                                    .rounded(px(6.))
                                    .overflow_hidden()
                                    // Paper, until there is something on it.
                                    .bg(c(0xffffff))
                                    .children(drawn.map(|d| img(d.0).w(px(d.1)).h(px(d.2)).rounded(px(6.)))),
                            )
                            .into_any_element()
                    }),
                )
                .size_full();
                div()
                    .relative()
                    .w_full()
                    .when(large, |d| d.h(px(high)))
                    .when(!large, |d| d.flex_1().min_h(px(120.)))
                    .rounded(px(14.))
                    .overflow_hidden()
                    .child(pages)
                    .when(count > 1, |d| {
                        d.child(
                            div().absolute().bottom(px(10.)).left_0().right_0().flex().justify_center().child(
                                div()
                                    .px(px(11.))
                                    .py(px(4.))
                                    .rounded(px(12.))
                                    .bg(rgba(0x000000c8))
                                    .text_size(px(12.))
                                    .child(format!("{at} / {count}")),
                            ),
                        )
                    })
                    .into_any_element()
            }
            Content::Film(film) => {
                if film.failed {
                    return note(if film.deaf {
                        "There are no speakers or headphones to play this on"
                    } else {
                        "Windows can't play this kind of file"
                    });
                }
                let size = panel.pixels.map(|(w, h)| (w as f32, h as f32)).or_else(|| {
                    let s = film.picture.as_ref()?.size(0);
                    Some((s.width.0 as f32, s.height.0 as f32))
                });
                let (bw, bh) = box_for(size.unwrap_or((16., 9.)));
                if !film.sound {
                    let fit = (((bw * scale) as u32).min(FILM.0), ((bh * scale) as u32).min(FILM.1));
                    if fit != film.fit {
                        film.fit = fit;
                        if let Some((player, _)) = &film.player {
                            player.tell(Order::Fit(fit.0, fit.1));
                        }
                    }
                }
                let side = if film.sound { bh.min(if large { 420. } else { 292. }) } else { bh };
                frame()
                    .id("film")
                    .h(px(bh))
                    .relative()
                    .flex()
                    .items_center()
                    .justify_center()
                    .map(|d| match &film.picture {
                        Some(p) => d.child(
                            img(p.clone())
                                .w(px(if film.sound { side } else { bw }))
                                .h(px(side))
                                .rounded(px(if large { 8. } else { 14. }))
                                .object_fit(ObjectFit::Contain),
                        ),
                        None => d.child(icon(name, if large { 88. } else { 48. }, color)),
                    })
                    .when(!film.playing && !film.sound, |d| {
                        d.child(
                            div().absolute().inset_0().flex().items_center().justify_center().child(
                                div()
                                    .size(px(if large { 68. } else { 48. }))
                                    .rounded_full()
                                    .bg(rgba(0x000000b0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(icon("play", if large { 26. } else { 19. }, t::TEXT)),
                            ),
                        )
                    })
                    .on_click(cx.listener(|f, _, _, cx| f.play_or_pause(cx)))
                    .into_any_element()
            }
            Content::Loading => frame().h(px(if large { high } else { 214_f32.min(high) })).into_any_element(),
            Content::Plain => note(""),
            Content::Failed(why) => note(why),
        }
    }
    /// How large a page is on screen.
    fn sheet(&self, ix: usize) -> (f32, f32) {
        match &self.panel {
            Some(Panel { content: Content::Book(book), .. }) => {
                let (w, h) = book.pdf.sizes.get(ix).copied().unwrap_or((1., 1.));
                (book.wide, (book.wide * h / w).round())
            }
            _ => (1., 1.),
        }
    }

    /// Play, where it is, and how loud.
    fn controls(&self, large: bool, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let Some(Panel { content: Content::Film(film), .. }) = &self.panel else { return None };
        if film.failed {
            return None;
        }
        let gone = if film.long > 0. { (film.now / film.long).clamp(0., 1.) as f32 } else { 0. };
        let (silent, loud) = (self.settings.muted, if self.settings.muted { 0. } else { self.settings.volume });
        let slider =
            |id: &'static str, label: &'static str, at: f32, of: Rc<Cell<Bounds<Pixels>>>, pull: Pull| {
                div()
                    .id(id)
                    .role(Role::Slider)
                    .aria_label(label)
                    .group(id)
                    .relative()
                    .h(px(26.))
                    .flex()
                    .items_center()
                    .child(canvas(move |b, _, _| of.set(b), |_, _, _, _| {}).absolute().size_full())
                    .child(
                        div().w_full().h(px(4.)).rounded(px(2.)).bg(c(0x3a3636)).child(
                            div().h_full().w(relative(at)).rounded(px(2.)).bg(c(if pull == Pull::Place { t::RED } else { t::SOFT })),
                        ),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(relative(at))
                            .ml(px(-5.))
                            .size(px(10.))
                            .rounded_full()
                            .bg(c(t::TEXT))
                            .when(self.pull != Some(pull), |d| d.invisible().group_hover(id, |s| s.visible())),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |f, e: &MouseDownEvent, _, cx| {
                            f.pull = Some(pull);
                            f.pull_to(e.position, cx);
                        }),
                    )
            };
        let play = button("play", if film.playing { "pause" } else { "play" }, if film.playing { "Pause" } else { "Play" }, true)
            .when(large, |d| d.tooltip(tip(if film.playing { "Pause  ·  P" } else { "Play  ·  P" })))
            .on_click(cx.listener(|f, _, _, cx| f.play_or_pause(cx)));
        let mute = button("mute", if silent { "mute" } else { "sound" }, if silent { "Sound on" } else { "Sound off" }, true)
            .tooltip(tip(if silent { "Sound on" } else { "Sound off" }))
            .on_click(cx.listener(|f, _, _, cx| f.mute(cx)));
        let clock = format!("{} / {}", format::clock(film.now), format::clock(film.long));
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(if large { 12. } else { 6. }))
                .child(play)
                .child(slider("place", "Place", gone, film.bar.clone(), Pull::Place).flex_1().min_w_0())
                .child(div().flex_none().text_size(px(12.)).text_color(c(t::GREY)).child(clock))
                .child(mute)
                .when(large, |d| d.child(slider("loud", "Volume", loud, film.loud.clone(), Pull::Volume).w(px(96.)).flex_none())),
        )
    }
}

impl Panel {
    fn about(&self) -> Vec<(&'static str, String)> {
        let e = &self.entry;
        let mut all = Vec::new();
        let facts = &self.facts;
        all.extend(facts.title.clone().map(|v| ("Title", v)));
        all.extend(facts.artist.clone().map(|v| ("Artist", v)));
        all.extend(facts.seconds.map(|s| ("Length", format::clock(s))));
        if let Content::Book(book) = &self.content {
            all.push(("Pages", book.pdf.sizes.len().to_string()));
        }
        all.extend(self.pixels.map(|(w, h)| ("Dimensions", format!("{w} × {h}"))));
        if !e.is_dir {
            all.push(("Size", format::size(e.size)));
        }
        all.extend(e.modified.map(|m| ("Modified", format::date(m, format::today()))));
        all
    }
}

/// What was read in the background.
enum Found {
    Picture(media::Picture),
    Pdf(Pdf),
    Text(String),
    No(&'static str),
}
impl Found {
    fn content(self) -> (Content, Option<(u32, u32)>) {
        match self {
            Found::Picture(p) => (Content::Image(p.image), Some((p.width, p.height)).filter(|p| p.0 > 0)),
            Found::Pdf(pdf) => {
                let list = ListState::new(pdf.sizes.len(), ListAlignment::Top, px(300.));
                let book = Book { pdf: Arc::new(pdf), list, pages: HashMap::new(), wanted: Vec::new(), drawing: None, wide: 0. };
                (Content::Book(book), None)
            }
            Found::Text(text) => (Content::Text(text.into()), None),
            Found::No(why) => (Content::Failed(why), None),
        }
    }
}
fn read(how: Option<Preview>, path: PathBuf, fine: bool) -> Found {
    let found = match how {
        Some(Preview::Image) => media::picture(&path, if fine { SIDE_LARGE } else { SIDE }).map(Found::Picture),
        Some(Preview::Pdf) => {
            return Pdf::open(&path).map_or(Found::No("This PDF can't be shown. It may have a password."), Found::Pdf);
        }
        Some(_) => media::text(&path).map(Found::Text),
        // How large the icon is says nothing about the program.
        None => show::icon(&path, 256).and_then(media::drawn).map(|p| Found::Picture(media::Picture { width: 0, height: 0, ..p })),
    };
    found.unwrap_or(Found::No("This file can't be previewed"))
}
