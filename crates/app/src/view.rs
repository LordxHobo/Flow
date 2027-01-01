//! How Flow looks. The measures are those of the approved mockup.
use crate::aim;
use crate::app::{Content, Flow, Panel};
use crate::theme::{self as t, c};
use crate::work::{About, Act};
use flow_core::band::Grid;
use flow_core::format;
use flow_core::history::{crumbs, title};
use flow_core::kind::{Kind, type_label};
use flow_core::listing::{Entry, SortBy};
use flow_core::settings::View;
use gpui::prelude::FluentBuilder as _;
use gpui::*;
use std::ops::Range;
use std::path::{Path, PathBuf};

const GAP: f32 = 10.;
const EDGE: f32 = 12.;
const SIDEBAR: f32 = 224.;
const PANEL: f32 = 316.;
const ROW: f32 = 38.;
const CELL: f32 = 172.;
const CELL_HIGH: f32 = 162.;
/// Below this the window is too narrow for the preview beside the files.
const ROOM_FOR_PANEL: f32 = 860.;

// What can be dragged.
#[derive(Clone)]
struct DragTab(usize, SharedString);
#[derive(Clone)]
struct DragPin(usize, SharedString);
/// Files. Which ones is in `Flow::work`; here is only the folder, if it is a single one, and what to
/// write beside the pointer.
#[derive(Clone)]
struct DragFiles(Option<PathBuf>, SharedString);

/// Lets files be dropped here, from Flow or from anywhere else, to go into a folder.
fn takes_files(d: Stateful<Div>, to: PathBuf, cx: &mut Context<Flow>) -> Stateful<Div> {
    let flow = cx.entity().downgrade();
    let (own, over, this, other) = (to.clone(), to.clone(), to.clone(), to);
    d.drag_over::<DragFiles>(move |s, d, _, cx| {
        if d.0.as_ref() == Some(&own) {
            return s;
        }
        aim_into(&flow, &own, cx);
        s.bg(c(0x3a2326))
    })
    .drag_over::<ExternalPaths>(move |s, d, _, _| {
        aim::into(d.paths(), &over);
        s.bg(c(0x3a2326))
    })
    .on_drop(cx.listener(move |f, _: &DragFiles, window, cx| {
        cx.stop_propagation();
        let from = std::mem::take(&mut f.work.dragged);
        f.drop_on(from, this.clone(), false, window, cx);
    }))
    .on_drop(cx.listener(move |f, d: &ExternalPaths, window, cx| {
        cx.stop_propagation();
        f.drop_on(d.paths().to_vec(), other.clone(), true, window, cx);
    }))
}
fn aim_into(flow: &WeakEntity<Flow>, to: &Path, cx: &App) {
    if let Some(flow) = flow.upgrade() {
        aim::into(&flow.read(cx).work.dragged, to);
    }
}

/// What hangs on the pointer while dragging.
struct Ghost(SharedString, Point<Pixels>);
impl Render for Ghost {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().pl(self.1.x + px(12.)).pt(self.1.y + px(8.)).child(
            div()
                .px(px(14.))
                .py(px(7.))
                .rounded(px(16.))
                .bg(c(t::CHOSEN))
                .border_1()
                .border_color(c(t::EDGE))
                .text_size(px(13.))
                .font_family("Inter")
                .text_color(c(t::TEXT))
                .child(self.0.clone())
                .children(aim::words(window.modifiers()).map(|w| div().text_size(px(12.)).text_color(c(t::GREY)).child(w))),
        )
    }
}

struct Tip(SharedString);
impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().pt(px(6.)).child(
            div()
                .px(px(11.))
                .py(px(6.))
                .rounded(px(12.))
                .bg(c(t::RAISED))
                .border_1()
                .border_color(c(t::EDGE))
                .text_size(px(12.))
                .font_family("Inter")
                .text_color(c(t::SOFT))
                .child(self.0.clone()),
        )
    }
}
fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView {
    let text = text.into();
    move |_, cx| cx.new(|_| Tip(text.clone())).into()
}

/// The menu of a pin or a drive.
fn menu_for(path: &Path, cx: &mut Context<Flow>) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
    let path = path.to_path_buf();
    cx.listener(move |f, e: &MouseDownEvent, _, cx| {
        cx.stop_propagation();
        f.show_menu(About::Place(path.clone()), e.position, cx);
    })
}

fn icon(name: &str, size: f32, color: u32) -> Svg {
    svg().path(format!("icons/{name}.svg")).size(px(size)).flex_none().text_color(c(color))
}
fn pill() -> Div {
    div().bg(c(t::PANEL)).border_1().border_color(c(t::EDGE)).rounded(px(22.))
}
/// The shadow of what lies on top.
fn under() -> Vec<BoxShadow> {
    vec![BoxShadow::new(px(0.), px(18.), rgba(0x000000b0).into()).blur_radius(px(50.))]
}
/// A button of words.
fn small(id: &'static str, label: &'static str) -> Stateful<Div> {
    words(id, label, t::HOVER)
}
fn words(id: &'static str, label: &'static str, over: u32) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .h(px(28.))
        .px(px(12.))
        .flex_none()
        .flex()
        .items_center()
        .rounded(px(14.))
        .text_color(c(t::SOFT))
        .hover(move |s| s.bg(c(over)))
        .child(label)
}
fn dot(on: bool) -> Div {
    div().size(px(6.)).rounded_full().flex_none().when(on, |d| d.bg(c(t::RED)))
}
fn button(id: impl Into<ElementId>, name: &str, label: &'static str, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .size(px(34.))
        .flex_none()
        .rounded(px(17.))
        .flex()
        .items_center()
        .justify_center()
        .when(on, |d| d.hover(|s| s.bg(c(t::HOVER))))
        .child(icon(name, 16., if on { t::TEXT } else { t::FAINT }))
}
fn icon_of(entry: &Entry) -> (&'static str, u32) {
    match entry.kind {
        Kind::Folder => ("folder", t::SOFT),
        Kind::Image => ("image", 0xb8b3b3),
        Kind::Video => ("video", 0xb8b3b3),
        Kind::Audio => ("audio", 0xb8b3b3),
        Kind::Archive => ("archive", 0xb8b3b3),
        Kind::Text => ("text", 0xb8b3b3),
        Kind::Document => ("document", 0xb8b3b3),
        Kind::App => ("app", 0xb8b3b3),
        Kind::Other => ("file", 0xb8b3b3),
    }
}
fn pin_icon(path: &Path, home: &Path) -> &'static str {
    let is = |dir: Option<PathBuf>| dir.as_deref() == Some(path);
    if path == home {
        "home"
    } else if is(dirs::download_dir()) {
        "download"
    } else if is(dirs::desktop_dir()) {
        "desktop"
    } else if is(dirs::document_dir()) {
        "text"
    } else if is(dirs::picture_dir()) {
        "image"
    } else if is(dirs::audio_dir()) {
        "audio"
    } else if is(dirs::video_dir()) {
        "video"
    } else {
        "folder-line"
    }
}
fn name_of(path: &Path, home: &Path) -> String {
    if path == home { "Home".into() } else { title(path) }
}

/// Drawn by the list itself, after it has settled where it is, so the bar is never a step behind.
struct Bar {
    flow: WeakEntity<Flow>,
    held: bool,
}
fn bar_high(high: f32, most: f32) -> Option<f32> {
    (most >= 1. && high >= 60.).then(|| (high * high / (high + most)).max(36.))
}
impl UniformListDecoration for Bar {
    fn compute(
        &self,
        _: Range<usize>,
        bounds: Bounds<Pixels>,
        offset: Point<Pixels>,
        item: Pixels,
        count: usize,
        _: &mut Window,
        _: &mut App,
    ) -> AnyElement {
        let high = f32::from(bounds.size.height);
        let most = f32::from(item) * count as f32 - high;
        let Some(bar) = bar_high(high, most) else { return div().into_any_element() };
        let moved = -f32::from(offset.y);
        let at = (moved / most).clamp(0., 1.) * (high - bar);
        let flow = self.flow.clone();
        div()
            .relative()
            .size_full()
            .child(
                div()
                    .id("bar")
                    .absolute()
                    .right_0()
                    // The list has moved everything in it, this too.
                    .top(px(at + moved))
                    .h(px(bar))
                    .w(px(12.))
                    .group("bar")
                    .occlude()
                    .child(
                        div()
                            .absolute()
                            .right(px(3.))
                            .top_0()
                            .h_full()
                            .w(px(4.))
                            .rounded(px(2.))
                            .bg(c(if self.held { t::GREY } else { 0x3a3636 }))
                            .group_hover("bar", |s| s.bg(c(t::GREY))),
                    )
                    .on_mouse_down(MouseButton::Left, move |e, _, cx| {
                        cx.stop_propagation();
                        flow.update(cx, |f, cx| {
                            let offset = f.tab().scroll.0.borrow().base_handle.offset().y;
                            f.bar = Some((e.position.y, offset));
                            cx.notify();
                        })
                        .ok();
                    }),
            )
            .into_any_element()
    }
}

impl Focusable for Flow {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Flow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let size = window.viewport_size();
        let panel = self.panel.is_some() && size.width > px(ROOM_FOR_PANEL);
        let mut wide = f32::from(size.width) - 2. * EDGE - SIDEBAR - GAP - 2.;
        if panel {
            wide -= PANEL + GAP;
        }
        // 14 on each side, and 8 between two of them.
        let columns = (((wide - 28. + 8.) / (CELL + 8.)).floor() as usize).max(1);
        if columns != self.columns {
            self.columns = columns;
            // Other rows now, so what is selected would be somewhere else.
            if self.settings.view == View::Grid {
                self.reveal();
            }
        }
        let strip = (self.tabs.len(), self.active, size.width);
        if strip != self.strip_for {
            self.strip_for = strip;
            self.strip.scroll_to_item(self.active);
            // The row scrolls one frame after it is asked to.
            cx.on_next_frame(window, |_, window, _| window.refresh());
        }
        if let Some(name) = self.rename_next.take() {
            self.begin_rename(name, window, cx);
        }
        self.check_cut();
        // The places under the pointer say so again while they are drawn.
        aim::nowhere();
        if cx.has_active_drag() {
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
        let name = name_of(self.tab().history.at(), &self.home);
        if window.window_title() != name {
            window.set_window_title(&name);
        }

        div()
            .id("flow")
            .key_context("Flow")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(MouseButton::Navigate(NavigationDirection::Back), cx.listener(|f, _, _, cx| f.back(cx)))
            .on_mouse_down(MouseButton::Navigate(NavigationDirection::Forward), cx.listener(|f, _, _, cx| f.forward(cx)))
            .on_modifiers_changed(cx.listener(|_, _: &ModifiersChangedEvent, window, cx| {
                if cx.has_active_drag() {
                    window.refresh();
                }
            }))
            .on_drag_move::<DragFiles>(cx.listener(|f, e: &DragMoveEvent<DragFiles>, window, cx| {
                // Out of the window: from here on it is a matter between programs.
                if !Bounds::new(Point::default(), window.viewport_size()).contains(&e.event.position) {
                    f.dragged_away(window, cx);
                }
            }))
            .relative()
            .size_full()
            .p(px(EDGE))
            .flex()
            .flex_col()
            .gap(px(GAP))
            .bg(c(t::BACK))
            .text_color(c(t::TEXT))
            .font_family("Inter")
            .text_size(px(13.))
            .line_height(px(18.))
            .child(self.top(window, cx))
            .child(
                div()
                    .flex()
                    .gap(px(GAP))
                    .flex_1()
                    .min_h_0()
                    .child(self.sidebar(cx))
                    .child(self.files(wide, cx))
                    .when(panel, |d| d.children(self.panel.as_ref().map(|p| self.preview(p)))),
            )
            .child(self.bottom(cx))
            .when(self.settings_open, |d| d.child(self.settings_card(cx)))
            .children(self.band_box())
            .child(follow(cx.entity()))
            .children(self.hints_card(wide, cx))
            .children(self.menu_card(cx))
            .children(self.confirm_card(cx))
    }
}

impl Flow {
    // ---- the top row ----

    fn top(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = self.tab();
        let can_up = tab.history.at().parent().is_some();
        // What is left for each tab. With many of them, only the one in front keeps its cross.
        let room = (f32::from(window.viewport_size().width) - 24. - 2. * 116. - 3. * 8. - 40. - 46.) / self.tabs.len() as f32;
        let crosses = room > 92.;
        div()
            .flex()
            .gap(px(8.))
            .h(px(44.))
            .flex_none()
            .child(
                pill()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .px(px(4.))
                    .flex_none()
                    .child(
                        button("back", "back", "Back", tab.history.can_back())
                            .tooltip(tip("Back  ·  Alt+Left"))
                            .on_click(cx.listener(|f, _, _, cx| f.back(cx))),
                    )
                    .child(
                        button("forward", "forward", "Forward", tab.history.can_forward())
                            .tooltip(tip("Forward  ·  Alt+Right"))
                            .on_click(cx.listener(|f, _, _, cx| f.forward(cx))),
                    )
                    .child(
                        button("up", "up", "Up one folder", can_up)
                            .tooltip(tip("Up one folder  ·  Alt+Up"))
                            .on_click(cx.listener(|f, _, _, cx| f.up(cx))),
                    ),
            )
            .child(
                pill()
                    .flex()
                    .items_center()
                    .gap(px(3.))
                    .px(px(4.))
                    .min_w_0()
                    .child(
                        div()
                            .id("tabs")
                            .flex()
                            .items_center()
                            .gap(px(3.))
                            .min_w_0()
                            .overflow_x_scroll()
                            .track_scroll(&self.strip)
                            .children(self.tabs.iter().enumerate().map(|(ix, tab)| {
                                let on = ix == self.active;
                                let label: SharedString = name_of(tab.history.at(), &self.home).into();
                                div()
                                    .id(("tab", tab.id))
                                    .role(Role::Tab)
                                    .aria_label(label.clone())
                                    .aria_selected(on)
                                    .flex()
                                    .items_center()
                                    .gap(px(9.))
                                    .h(px(34.))
                                    .pl(px(14.))
                                    .pr(px(14.))
                                    .min_w(px(if on { 96. } else { 64. }))
                                    .max_w(px(210.))
                                    .rounded(px(17.))
                                    .map(|d| if on { d.bg(c(t::CHOSEN)) } else { d.text_color(c(t::GREY)).hover(|s| s.bg(c(t::HOVER))) })
                                    .font_weight(if on { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                                    .on_mouse_down(MouseButton::Left, cx.listener(move |f, _, _, cx| f.activate(ix, cx)))
                                    .on_mouse_down(MouseButton::Middle, cx.listener(move |f, _, _, cx| f.close_tab(ix, cx)))
                                    .on_drag(DragTab(ix, label.clone()), |d, at, _, cx| cx.new(|_| Ghost(d.1.clone(), at)))
                                    .drag_over::<DragTab>(|s, _, _, _| s.bg(c(t::CHOSEN)))
                                    .on_drop(cx.listener(move |f, d: &DragTab, _, cx| f.move_tab(d.0, ix, cx)))
                                    .map(|d| takes_files(d, tab.shown.clone(), cx))
                                    .when(on, |d| d.child(dot(true)))
                                    .child(div().min_w_0().truncate().child(label))
                                    .when(crosses || on, |d| {
                                        d.pr(px(6.)).child(
                                            div()
                                                .id(("close", tab.id))
                                                .role(Role::Button)
                                                .aria_label("Close tab")
                                                .size(px(24.))
                                                .flex_none()
                                                .rounded(px(12.))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .hover(|s| s.bg(c(0x3a3636)))
                                                .child(icon("close", 13., 0xb0abab))
                                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                                .on_click(cx.listener(move |f, _, _, cx| f.close_tab(ix, cx))),
                                        )
                                    })
                            })),
                    )
                    .child(
                        button("new-tab", "plus", "New tab", true)
                            .tooltip(tip("New tab  ·  Ctrl+T"))
                            .on_click(cx.listener(|f, _, _, cx| f.open_tab(f.home.clone(), true, cx))),
                    ),
            )
            // The window is moved by what is left of the row.
            .child(
                div()
                    .id("move")
                    .flex_1()
                    .min_w(px(40.))
                    .window_control_area(WindowControlArea::Drag)
                    .when(!cfg!(windows), |d| d.on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())),
            )
            .child({
                let max = window.is_maximized();
                pill()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .px(px(4.))
                    .flex_none()
                    .child(
                        button("min", "minimize", "Minimise", true)
                            .window_control_area(WindowControlArea::Min)
                            .when(!cfg!(windows), |d| d.on_click(|_, window, _| window.minimize_window())),
                    )
                    .child(
                        button("max", if max { "restore" } else { "maximize" }, "Maximise", true)
                            .window_control_area(WindowControlArea::Max)
                            .when(!cfg!(windows), |d| d.on_click(|_, window, _| window.zoom_window())),
                    )
                    .child(
                        button("quit", "close", "Close window", true)
                            .window_control_area(WindowControlArea::Close)
                            .when(!cfg!(windows), |d| d.on_click(|_, window, _| window.remove_window())),
                    )
            })
    }

    // ---- the sidebar ----

    fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let at = self.tab().history.at();
        let heading = |text: &'static str| div().px(px(12.)).pb(px(8.)).text_size(px(12.)).text_color(c(t::GREY)).child(text);
        let pins = self.pins();
        let dragging = cx.has_active_drag();
        div().w(px(SIDEBAR)).flex_none().child(
            pill()
                .id("sidebar")
                .size_full()
                .flex()
                .flex_col()
                .overflow_hidden()
                .drag_over::<DragFiles>(|s, d, _, _| {
                    if d.0.is_none() {
                        return s;
                    }
                    aim::pin();
                    s.border_color(c(t::RED))
                })
                .drag_over::<ExternalPaths>(|s, d, _, _| {
                    if !d.paths().iter().any(|p| p.is_dir()) {
                        return s;
                    }
                    aim::pin();
                    s.border_color(c(t::RED))
                })
                .on_drop(cx.listener(|f, d: &DragFiles, _, cx| {
                    if let Some(folder) = &d.0 {
                        f.pin(folder.clone(), None, cx);
                    }
                }))
                .on_drop(cx.listener(|f, d: &ExternalPaths, _, cx| {
                    for p in d.paths().iter().filter(|p| p.is_dir()) {
                        f.pin(p.clone(), None, cx);
                    }
                }))
                .child(
                    div()
                        .id("places")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .px(px(8.))
                        .pt(px(16.))
                        .pb(px(8.))
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(heading("Pinned"))
                        .when(pins.is_empty(), |d| {
                            d.child(div().px(px(12.)).text_color(c(t::GREY)).child("Drag a folder here to keep it close."))
                        })
                        .children(pins.iter().enumerate().map(|(ix, path)| {
                            let on = path == at;
                            let label: SharedString = name_of(path, &self.home).into();
                            let (go, tab) = (path.clone(), path.clone());
                            let group = SharedString::from(format!("pin-{ix}"));
                            div()
                                .id(("pin", ix))
                                .relative()
                                // So that only one place at a time says that it will take what is dragged.
                                .when(dragging, |d| d.occlude())
                                .group(group.clone())
                                .role(Role::Button)
                                .aria_label(label.clone())
                                .flex()
                                .flex_none()
                                .items_center()
                                .gap(px(11.))
                                .h(px(36.))
                                .pl(px(12.))
                                .pr(px(6.))
                                .rounded(px(18.))
                                .map(|d| {
                                    if on {
                                        d.bg(c(t::CHOSEN)).font_weight(FontWeight::SEMIBOLD)
                                    } else {
                                        d.text_color(c(t::SOFT)).font_weight(FontWeight::MEDIUM).hover(|s| s.bg(c(t::HOVER)))
                                    }
                                })
                                .child(icon(pin_icon(path, &self.home), 16., if on { t::TEXT } else { t::SOFT }))
                                .child(div().flex_1().min_w_0().truncate().child(label.clone()))
                                .child(
                                    div()
                                        .id(("unpin", ix))
                                        .role(Role::Button)
                                        .aria_label("Unpin")
                                        .size(px(24.))
                                        .rounded(px(12.))
                                        .relative()
                                        .flex()
                                        .flex_none()
                                        .items_center()
                                        .justify_center()
                                        .child(
                                            div()
                                                .absolute()
                                                .inset_0()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .child(dot(on))
                                                .group_hover(group.clone(), |s| s.invisible()),
                                        )
                                        .child(div().invisible().group_hover(group, |s| s.visible()).child(icon("close", 12., t::GREY)))
                                        .hover(|s| s.bg(c(0x3a3636)))
                                        .tooltip(tip("Unpin"))
                                        .on_click(cx.listener(move |f, _, _, cx| {
                                            cx.stop_propagation();
                                            f.unpin(ix, cx);
                                        })),
                                )
                                .on_click(cx.listener(move |f, _, _, cx| f.go(go.clone(), cx)))
                                .on_mouse_down(MouseButton::Middle, cx.listener(move |f, _, _, cx| f.open_tab(tab.clone(), false, cx)))
                                .on_drag(DragPin(ix, label), |d, at, _, cx| cx.new(|_| Ghost(d.1.clone(), at)))
                                .drag_over::<DragPin>(|s, _, _, _| s.bg(c(t::CHOSEN)))
                                .on_drop(cx.listener(move |f, d: &DragPin, _, cx| f.move_pin(d.0, ix, cx)))
                                .map(|d| takes_files(d, path.clone(), cx))
                                .on_mouse_down(MouseButton::Right, menu_for(path, cx))
                                // Between two pins a folder is pinned; on one, things go into it.
                                .child(
                                    div()
                                        .id(("between", ix))
                                        .when(dragging, |d| d.occlude())
                                        .absolute()
                                        .left(px(8.))
                                        .right(px(8.))
                                        .top(px(-7.))
                                        .h(px(12.))
                                        .drag_over::<DragFiles>(|s, d, _, _| {
                                            if d.0.is_none() {
                                                return s;
                                            }
                                            aim::pin();
                                            s.border_b_2().border_color(c(t::RED))
                                        })
                                        .on_drop(cx.listener(move |f, d: &DragFiles, _, cx| {
                                            cx.stop_propagation();
                                            if let Some(folder) = &d.0 {
                                                f.pin(folder.clone(), Some(ix), cx);
                                            }
                                        })),
                                )
                        }))
                        .child(div().h(px(18.)).flex_none())
                        .child(heading("Drives"))
                        .children(self.drives.iter().enumerate().map(|(ix, (root, drive))| {
                            let on = at == root;
                            let (go, tab) = (root.clone(), root.clone());
                            let letter = title(root);
                            let label: SharedString = drive.as_ref().map_or_else(|| letter.clone(), |d| d.label.clone()).into();
                            // A long name gives way, the letter does not.
                            let name = label.strip_suffix(&format!(" ({letter})")).map(str::to_string);
                            let free = drive.as_ref().filter(|d| d.total > 0).map(|d| format!("{} free", format::size(d.free)));
                            let used = drive.as_ref().filter(|d| d.total > 0).map(|d| 1. - d.free as f32 / d.total as f32);
                            div()
                                .id(("drive", ix))
                                .when(dragging, |d| d.occlude())
                                .map(|d| takes_files(d, root.clone(), cx))
                                .on_mouse_down(MouseButton::Right, menu_for(root, cx))
                                .role(Role::Button)
                                .aria_label(label.clone())
                                .flex()
                                .flex_none()
                                .flex_col()
                                .gap(px(8.))
                                .px(px(12.))
                                .py(px(10.))
                                .rounded(px(16.))
                                .map(|d| if on { d.bg(c(t::CHOSEN)) } else { d.hover(|s| s.bg(c(t::HOVER))) })
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(8.))
                                        .justify_between()
                                        .child(match name {
                                            Some(name) => div()
                                                .flex()
                                                .min_w_0()
                                                .gap(px(4.))
                                                .child(div().min_w_0().truncate().child(name))
                                                .child(div().flex_none().child(format!("({letter})"))),
                                            None => div().child(label),
                                        })
                                        .children(free.map(|f| div().flex_none().text_size(px(12.)).text_color(c(t::GREY)).child(f))),
                                )
                                .child(div().h(px(3.)).rounded(px(2.)).bg(c(0x2a2727)).children(used.map(|u| {
                                    // Nearly full is worth a colour.
                                    div().h_full().rounded(px(2.)).w(relative(u)).bg(c(if u > 0.92 { t::RED } else { t::SOFT }))
                                })))
                                .on_click(cx.listener(move |f, _, _, cx| f.go(go.clone(), cx)))
                                .on_mouse_down(MouseButton::Middle, cx.listener(move |f, _, _, cx| f.open_tab(tab.clone(), false, cx)))
                        })),
                )
                .child(
                    div().p(px(8.)).flex_none().child(
                        div()
                            .id("settings")
                            .role(Role::Button)
                            .aria_label("Settings")
                            .flex()
                            .items_center()
                            .gap(px(11.))
                            .h(px(36.))
                            .px(px(12.))
                            .rounded(px(18.))
                            .text_color(c(t::GREY))
                            .font_weight(FontWeight::MEDIUM)
                            .hover(|s| s.bg(c(t::HOVER)))
                            .child(icon("settings", 16., t::GREY))
                            .child("Settings")
                            .on_click(cx.listener(|f, _, _, cx| {
                                f.settings_open = true;
                                cx.notify();
                            })),
                    ),
                ),
        )
    }

    // ---- the files ----

    fn files(&self, wide: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = self.tab();
        let grid = self.settings.view == View::Grid;
        let toggle = |id: &'static str, name: &str, label: &'static str, on: bool| {
            button(id, name, label, true).w(px(36.)).h(px(32.)).rounded(px(16.)).when(on, |d| d.bg(c(t::CHOSEN)))
        };
        let steps = crumbs(tab.history.at(), &self.home);
        let last = steps.len() - 1;
        // Deep folders keep the start and the end of the way.
        let room = ((wide - 150.) / 120.).max(2.) as usize;
        let hide = if steps.len() > room { 1..steps.len() + 1 - room } else { 0..0 };

        let body = if let Some(error) = tab.error {
            self.message(error.message(), "Press F5 to try again")
        } else if tab.slow {
            self.message("Opening…", "")
        } else if tab.empty() {
            let hidden = !self.settings.show_hidden;
            self.message("This folder is empty", if hidden { "Hidden files are not shown  ·  Ctrl+H" } else { "" })
        } else {
            let count = tab.entries.len();
            let rows = if grid { count.div_ceil(self.columns) } else { count };
            let list = uniform_list(
                "files",
                rows,
                cx.processor(move |f, range: Range<usize>, _, cx| if grid { f.cells(range, cx) } else { f.rows(range, wide, cx) }),
            )
            .size_full()
            .with_decoration(Bar { flow: cx.entity().downgrade(), held: self.bar.is_some() })
            .track_scroll(&tab.scroll);
            div().flex_1().min_h_0().child(list).into_any_element()
        };

        pill()
            .id("content")
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .overflow_hidden()
            .pb(px(8.))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|f, e: &MouseDownEvent, window, cx| {
                    window.focus(&f.focus, cx);
                    let base = if e.modifiers.control || e.modifiers.shift { f.tab().sel.names() } else { Vec::new() };
                    if base.is_empty() {
                        f.deselect(cx);
                    }
                    f.begin_band(e, base);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|f, e: &MouseDownEvent, window, cx| {
                    window.focus(&f.focus, cx);
                    f.deselect(cx);
                    f.show_menu(About::Space, e.position, cx);
                }),
            )
            .drag_over::<DragFiles>({
                let (flow, here) = (cx.entity().downgrade(), tab.shown.clone());
                move |s, _, _, cx| {
                    aim_into(&flow, &here, cx);
                    s
                }
            })
            .on_drop(cx.listener(|f, _: &DragFiles, window, cx| {
                // Only with Ctrl, to make copies beside the originals.
                let (from, to) = (std::mem::take(&mut f.work.dragged), f.tab().shown.clone());
                f.drop_on(from, to, false, window, cx);
            }))
            .drag_over::<ExternalPaths>({
                let here = tab.shown.clone();
                move |s, d, _, _| {
                    aim::into(d.paths(), &here);
                    s.border_color(c(t::RED))
                }
            })
            .on_drop(cx.listener(|f, d: &ExternalPaths, window, cx| {
                let to = f.tab().shown.clone();
                f.drop_on(d.paths().to_vec(), to, true, window, cx);
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(56.))
                    .pl(px(14.))
                    .pr(px(12.))
                    .flex_none()
                    .map(|d| match &self.path {
                        Some(bar) => d.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .mr(px(12.))
                                .px(px(14.))
                                .py(px(7.))
                                .rounded(px(18.))
                                .bg(c(t::BACK))
                                .border_1()
                                .border_color(c(if bar.wrong { t::RED } else { 0x3a3636 }))
                                .text_size(px(14.))
                                .child(bar.field.clone()),
                        ),
                        None => d.child(
                            div()
                                .id("way")
                                .flex()
                                .flex_1()
                                .h_full()
                                .min_w_0()
                                .overflow_hidden()
                                .items_center()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|f, _, window, cx| {
                                        cx.stop_propagation();
                                        f.type_path(window, cx);
                                    }),
                                )
                                .children(steps.into_iter().enumerate().filter(|(i, _)| !hide.contains(i)).map(|(i, (name, path))| {
                                    let cut = !hide.is_empty() && i == 0;
                                    div()
                                        .flex()
                                        .items_center()
                                        .min_w(px(24.))
                                        .child(
                                            div()
                                                .id(("step", i))
                                                .role(Role::Button)
                                                .h(px(32.))
                                                .px(px(9.))
                                                .min_w_0()
                                                .flex()
                                                .items_center()
                                                .rounded(px(16.))
                                                .text_size(px(15.))
                                                .map(|d| {
                                                    if i == last {
                                                        d.font_weight(FontWeight::SEMIBOLD)
                                                    } else {
                                                        d.font_weight(FontWeight::MEDIUM)
                                                            .text_color(c(t::GREY))
                                                            .hover(|s| s.bg(c(t::HOVER)))
                                                    }
                                                })
                                                .child(div().truncate().child(name))
                                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                                .map(|d| takes_files(d, path.clone(), cx))
                                                .on_click(cx.listener(move |f, _, _, cx| f.go(path.clone(), cx))),
                                        )
                                        .when(i != last, |d| {
                                            d.child(div().text_color(c(t::FAINT)).child(if cut { "/  …  /" } else { "/" }))
                                        })
                                })),
                        ),
                    })
                    .child(
                        toggle("list", "list", "List view", !grid)
                            .tooltip(tip("List"))
                            .on_click(cx.listener(|f, _, _, cx| f.change(cx, |s| s.view = View::List))),
                    )
                    .child(
                        toggle("grid", "grid", "Grid view", grid)
                            .tooltip(tip("Grid"))
                            .on_click(cx.listener(|f, _, _, cx| f.change(cx, |s| s.view = View::Grid))),
                    )
                    .child(
                        toggle("panel", "panel", "Preview panel", self.settings.preview)
                            .ml(px(8.))
                            .tooltip(tip(if self.settings.preview { "Preview is on  ·  Alt+P" } else { "Preview is off  ·  Alt+P" }))
                            .on_click(cx.listener(|f, _, _, cx| f.change(cx, |s| s.preview = !s.preview))),
                    ),
            )
            .when(!grid && tab.error.is_none() && !tab.empty(), |d| d.child(self.columns_row(wide, cx)))
            .child(body)
    }

    fn message(&self, what: &'static str, more: &'static str) -> AnyElement {
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .pb(px(56.))
            .child(div().text_size(px(15.)).font_weight(FontWeight::MEDIUM).text_color(c(t::SOFT)).child(what))
            .child(div().text_color(c(t::GREY)).child(more))
            .into_any_element()
    }

    fn columns_row(&self, wide: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let order = self.settings.order;
        let head = |id: &'static str, by: SortBy, label: &'static str, right: bool| {
            let on = order.by == by;
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(label)
                .h(px(24.))
                .flex()
                .items_center()
                .gap(px(4.))
                .when(right, |d| d.justify_end())
                .hover(|s| s.text_color(c(t::TEXT)))
                .when(on, |d| d.text_color(c(t::SOFT)))
                .child(label)
                .when(on, |d| d.child(icon(if order.descending { "sort-down" } else { "sort" }, 12., t::SOFT)))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |f, _, _, cx| f.sort(by, cx)))
        };
        let (dates, types) = shown_columns(wide);
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(30.))
            .mx(px(8.))
            .pl(px(42.))
            .pr(px(14.))
            .text_size(px(12.))
            .text_color(c(t::GREY))
            .child(div().flex_1().min_w_0().flex().child(head("by-name", SortBy::Name, "Name", false)))
            .when(dates, |d| d.child(div().w(px(150.)).flex_none().flex().child(head("by-date", SortBy::Modified, "Modified", false))))
            .when(types, |d| d.child(div().w(px(140.)).flex_none().flex().child(head("by-type", SortBy::Type, "Type", false))))
            .child(div().w(px(84.)).flex_none().flex().justify_end().child(head("by-size", SortBy::Size, "Size", true)))
    }

    /// What rows and cells have in common: clicks and dragging.
    fn item(&self, ix: usize, entry: &Entry, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = self.tab().sel.has(&entry.name);
        let path = self.tab().shown.join(&entry.name);
        let is_dir = entry.is_dir;
        div()
            .id(("item", ix))
            .role(Role::ListItem)
            .aria_label(entry.name.clone())
            .aria_selected(on)
            .map(|d| if on { d.bg(c(t::CHOSEN)) } else { d.hover(|s| s.bg(c(t::HOVER))) })
            .when(entry.hidden || self.is_cut(&path), |d| d.opacity(0.5))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |f, event: &MouseDownEvent, window, cx| {
                    window.focus(&f.focus, cx);
                    let base = if event.modifiers.control || event.modifiers.shift { f.tab().sel.names() } else { Vec::new() };
                    f.press(ix, event, cx);
                    // Its icon and name drag the file. The rest of it is as good as empty space.
                    if !std::mem::take(&mut f.grip) {
                        f.begin_band(event, base);
                    }
                    cx.stop_propagation();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |f, event: &MouseDownEvent, window, cx| {
                    window.focus(&f.focus, cx);
                    f.menu_on(ix, event.position, cx);
                    cx.stop_propagation();
                }),
            )
            .on_click(cx.listener(move |f, event: &ClickEvent, _, cx| match event.click_count() {
                2 => f.double_click(cx),
                1 if !event.modifiers().modified() => f.release(ix, cx),
                _ => {}
            }))
            .when(is_dir, |d| {
                let tab = path.clone();
                let d = if cx.has_active_drag() { d.occlude() } else { d };
                takes_files(d, path, cx)
                    .on_mouse_down(MouseButton::Middle, cx.listener(move |f, _, _, cx| f.open_tab(tab.clone(), false, cx)))
            })
    }

    /// The part of an entry that drags the file.
    fn grip(&self, part: &'static str, ix: usize, entry: &Entry, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = self.tab().sel.has(&entry.name);
        let path = self.tab().shown.join(&entry.name);
        div().id((part, ix)).on_mouse_down(MouseButton::Left, cx.listener(|f, _, _, _| f.grip = true)).on_drag(
            {
                let many = self.tab().sel.len();
                let all = on && many > 1;
                let label = if all { format::count(many, "item", "items") } else { entry.name.clone() };
                DragFiles((entry.is_dir && !all).then(|| path.clone()), label.into())
            },
            {
                let flow = cx.entity().downgrade();
                move |d, at, _, cx| {
                    flow.update(cx, |f, cx| {
                        f.drag(ix);
                        cx.notify();
                    })
                    .ok();
                    cx.new(|_| Ghost(d.1.clone(), at))
                }
            },
        )
    }

    /// The name, or the field to change it in.
    fn name(&self, e: &Entry) -> Div {
        match &self.rename {
            Some(r) if r.name == e.name => div()
                .px(px(7.))
                .py(px(2.))
                .mx(px(-8.))
                .rounded(px(9.))
                .bg(c(t::BACK))
                .border_1()
                .border_color(c(t::RED))
                .child(r.field.clone()),
            _ => div().truncate().child(e.name.clone()),
        }
    }

    fn rows(&mut self, range: Range<usize>, wide: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let entries = self.tab().entries.clone();
        let today = format::today();
        let (dates, types) = shown_columns(wide);
        range
            .filter_map(|ix| {
                let e = entries.get(ix)?;
                let (name, color) = icon_of(e);
                let row = self
                    .item(ix, e, cx)
                    .flex()
                    .items_center()
                    .h(px(ROW))
                    .w_full()
                    .px(px(14.))
                    .rounded(px(14.))
                    .child(
                        div().flex_1().h_full().min_w_0().flex().pr(px(16.)).child(
                            self.grip("grip", ix, e, cx)
                                .h_full()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .pr(px(10.))
                                // The field for a new name needs more room than the old name took.
                                .when(self.rename.as_ref().is_some_and(|r| r.name == e.name), |d| d.w_full())
                                .child(div().w(px(28.)).flex_none().child(icon(name, 17., color)))
                                .child(div().flex_1().min_w_0().text_color(c(t::TEXT)).font_weight(FontWeight::MEDIUM).child(self.name(e))),
                        ),
                    )
                    .text_color(c(t::GREY))
                    .when(dates, |d| {
                        d.child(
                            div().w(px(150.)).flex_none().truncate().child(e.modified.map(|m| format::date(m, today)).unwrap_or_default()),
                        )
                    })
                    .when(types, |d| d.child(div().w(px(140.)).flex_none().pr(px(8.)).truncate().child(type_label(&e.name, e.is_dir))))
                    .child(div().w(px(84.)).flex_none().flex().justify_end().child(if e.is_dir {
                        String::new()
                    } else {
                        format::size(e.size)
                    }));
                Some(div().w_full().px(px(8.)).child(row).into_any_element())
            })
            .collect()
    }

    fn cells(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let entries = self.tab().entries.clone();
        let folder = self.tab().shown.clone();
        let columns = self.columns;
        range
            .map(|row| {
                let mut line = div().flex().gap(px(8.)).px(px(14.)).pb(px(8.)).h(px(CELL_HIGH)).w_full();
                for ix in row * columns..(row + 1) * columns {
                    // Empty places keep the last row in line with the others.
                    let Some(e) = entries.get(ix) else {
                        line = line.child(div().flex_1().min_w_0().p(px(10.)));
                        continue;
                    };
                    let (name, color) = icon_of(e);
                    let picture = match self.thumb(&folder, e, cx) {
                        Some(image) => img(image).size_full().rounded(px(12.)).object_fit(ObjectFit::Cover).into_any_element(),
                        None => icon(name, if e.is_dir { 72. } else { 42. }, color).into_any_element(),
                    };
                    line = line.child(
                        self.item(ix, e, cx)
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .p(px(10.))
                            .flex()
                            .flex_col()
                            .gap(px(10.))
                            .rounded(px(18.))
                            .child(
                                self.grip("picture", ix, e, cx)
                                    .h(px(104.))
                                    .w_full()
                                    .flex_none()
                                    .rounded(px(12.))
                                    .overflow_hidden()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .when(!e.is_dir, |d| d.bg(c(t::TILE)))
                                    .child(picture),
                            )
                            .child(self.grip("grip", ix, e, cx).w_full().text_center().font_weight(FontWeight::MEDIUM).child(self.name(e))),
                    );
                }
                line.into_any_element()
            })
            .collect()
    }

    /// How high the list and its bar are, and how far the list can move.
    fn bar_measures(&self) -> Option<(f32, f32, f32)> {
        let state = self.tab().scroll.0.borrow();
        let high = f32::from(state.base_handle.bounds().size.height);
        let most = f32::from(state.base_handle.max_offset().y).abs();
        bar_high(high, most).map(|bar| (high, most, bar))
    }
    fn band_box(&self) -> Option<impl IntoElement> {
        let (area, bounds, offset) = self.band_area()?;
        // On screen, and no further than the list goes.
        let y = |y: f32| (bounds.top() + offset + px(y)).clamp(bounds.top(), bounds.bottom());
        let x = |x: f32| (bounds.left() + px(x)).clamp(bounds.left(), bounds.right());
        let (left, top) = (x(area.left), y(area.top));
        Some(
            div()
                .absolute()
                .left(left)
                .top(top)
                .w((x(area.right) - left).max(px(1.)))
                .h((y(area.bottom) - top).max(px(1.)))
                .rounded(px(6.))
                .bg(rgba(0xef54611f))
                .border_1()
                .border_color(rgba(0xef5461b0)),
        )
    }
    fn drag_bar(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some((from, offset)) = self.bar else { return };
        // Let go outside the window.
        if e.pressed_button != Some(MouseButton::Left) {
            self.bar = None;
            cx.notify();
            return;
        }
        if let Some((high, most, bar)) = self.bar_measures() {
            let by = f32::from(e.position.y - from) / (high - bar).max(1.) * most;
            let handle = self.tab().scroll.0.borrow().base_handle.clone();
            handle.set_offset(point(px(0.), px((f32::from(offset) - by).clamp(-most, 0.))));
            cx.notify();
        }
    }

    // ---- the preview ----

    fn preview(&self, panel: &Panel) -> impl IntoElement {
        let e = &panel.entry;
        let (name, color) = icon_of(e);
        let frame = || div().w_full().rounded(px(14.)).bg(c(t::TILE)).overflow_hidden();
        let picture = |source: ImageSource| {
            // As high as the picture needs, within reason.
            let high = panel.pixels.map_or(214., |(w, h)| (292. * h as f32 / w.max(1) as f32).clamp(120., 380.));
            frame()
                .h(px(high))
                .flex_none()
                .child(img(source).size_full().rounded(px(14.)).object_fit(ObjectFit::Contain))
                .into_any_element()
        };
        let content = match &panel.content {
            Content::Image(image) => picture(image.clone().into()),
            Content::Svg(path) => picture(path.clone().into()),
            Content::Text(text) => frame()
                .id("text")
                .flex_1()
                .min_h(px(120.))
                .overflow_y_scroll()
                .p(px(14.))
                .font_family(if cfg!(windows) { "Consolas" } else { "monospace" })
                .text_size(px(12.))
                .line_height(px(18.))
                .text_color(c(t::SOFT))
                .child(if text.is_empty() { "This file is empty".into() } else { text.clone() })
                .into_any_element(),
            Content::Loading => frame().h(px(214.)).flex_none().into_any_element(),
            Content::Failed => frame()
                .h(px(214.))
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(12.))
                .items_center()
                .justify_center()
                .child(icon(name, 48., color))
                .child(div().text_color(c(t::GREY)).child("This file can't be previewed"))
                .into_any_element(),
        };
        let fact = |k: &'static str, v: String| {
            div()
                .flex()
                .justify_between()
                .gap(px(16.))
                .child(div().text_color(c(t::GREY)).child(k))
                .child(div().min_w_0().truncate().child(v))
        };
        pill()
            .w(px(PANEL))
            .flex_none()
            .p(px(11.))
            .flex()
            .flex_col()
            .gap(px(16.))
            .overflow_hidden()
            .child(content)
            .child(
                div()
                    .px(px(6.))
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .child(
                        div().text_size(px(16.)).line_height(px(21.)).font_weight(FontWeight::SEMIBOLD).line_clamp(3).child(e.name.clone()),
                    )
                    .child(div().text_color(c(t::GREY)).child(type_label(&e.name, false))),
            )
            .child(
                div()
                    .px(px(6.))
                    .pb(px(6.))
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(9.))
                    .child(fact("Size", format::size(e.size)))
                    .children(e.modified.map(|m| fact("Modified", format::date(m, format::today()))))
                    .children(panel.pixels.map(|(w, h)| fact("Dimensions", format!("{w} × {h}")))),
            )
    }

    // ---- the bottom ----

    fn bottom(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = self.tab();
        let sum: u64 = if tab.sel.is_empty() { 0 } else { tab.entries.iter().filter(|e| tab.sel.has(&e.name)).map(|e| e.size).sum() };
        let mut chosen = String::new();
        if !tab.sel.is_empty() {
            chosen = format!("{} selected", tab.sel.len());
            if sum > 0 {
                chosen += &format!("  ·  {}", format::size(sum));
            }
        }
        let part = || pill().rounded(px(20.)).flex().items_center().gap(px(10.)).px(px(18.));
        div()
            .flex()
            .flex_none()
            .justify_center()
            .gap(px(8.))
            .h(px(40.))
            .child(
                part()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(format::count(tab.entries.len(), "item", "items")))
                    .when(!chosen.is_empty(), |d| d.child(div().text_color(c(t::GREY)).child(chosen))),
            )
            // A job that is over in a moment is not worth a pill.
            .children(self.work.jobs.iter().filter(|j| j.since.elapsed().as_millis() > 250).take(2).map(|job| {
                let (done, shared) = (job.shared.progress(), job.shared.clone());
                let stopping = shared.stopped();
                part()
                    .pr(px(6.))
                    .gap(px(14.))
                    .max_w(px(480.))
                    .child(dot(true))
                    .child(div().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(job.label.clone()))
                    .child(
                        div()
                            .w(px(120.))
                            .h(px(3.))
                            .flex_none()
                            .rounded(px(2.))
                            .bg(c(0x2a2727))
                            .child(div().h_full().w(relative(done)).rounded(px(2.)).bg(c(t::TEXT))),
                    )
                    .child(div().w(px(34.)).flex_none().text_color(c(t::GREY)).child(format!("{:.0}%", done * 100.)))
                    .child(small("stop", if stopping { "Stopping…" } else { "Cancel" }).on_click(move |_, _, _| shared.stop()))
            }))
            .children(self.toast.clone().map(|(what, undo)| {
                let undo = undo.filter(|u| !u.1.is_empty());
                part()
                    .when(undo.is_some(), |d| d.pr(px(6.)))
                    .max_w(px(600.))
                    .child(dot(true))
                    .child(div().min_w_0().truncate().child(what))
                    .children(
                        undo.map(|(number, label)| small("undo", label).on_click(cx.listener(move |f, _, _, cx| f.undo(Some(number), cx)))),
                    )
            }))
    }

    // ---- what lies on top ----

    fn hints_card(&self, wide: f32, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let bar = self.path.as_ref().filter(|b| !b.hints.is_empty())?;
        Some(
            div()
                .id("hints")
                .absolute()
                .occlude()
                .left(px(EDGE + SIDEBAR + GAP + 15.))
                .top(px(EDGE + 44. + GAP + 54.))
                .w(px((wide - 160.).clamp(200., 620.)))
                .p(px(6.))
                .rounded(px(20.))
                .bg(c(t::RAISED))
                .border_1()
                .border_color(c(0x353131))
                .shadow(under())
                .children(bar.hints.iter().enumerate().map(|(ix, hint)| {
                    let to = hint.clone();
                    div()
                        .id(("hint", ix))
                        .flex()
                        .items_center()
                        .gap(px(11.))
                        .h(px(34.))
                        .px(px(12.))
                        .rounded(px(14.))
                        .when(bar.pick == Some(ix), |d| d.bg(c(t::CHOSEN)))
                        .hover(|s| s.bg(c(t::HOVER)))
                        .child(icon("folder", 15., t::SOFT))
                        .child(div().min_w_0().truncate().child(title(hint)))
                        // Before the field notices that it lost the keyboard.
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |f, _, window, cx| {
                                cx.stop_propagation();
                                f.go_typed(to.clone(), window, cx);
                            }),
                        )
                })),
        )
    }

    fn menu_card(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let menu = self.menu.as_ref()?;
        let close = |f: &mut Self, _: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>| {
            f.menu = None;
            cx.stop_propagation();
            cx.notify();
        };
        let card = div()
            .id("menu")
            .role(Role::Menu)
            .occlude()
            .w(px(250.))
            .p(px(6.))
            .rounded(px(20.))
            .bg(c(t::RAISED))
            .border_1()
            .border_color(c(0x353131))
            .shadow(under())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .children(menu.items.iter().enumerate().map(|(ix, item)| {
                let act = item.act;
                div()
                    .id(("entry", ix))
                    .role(Role::MenuItem)
                    .aria_label(item.label.clone())
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(34.))
                    .px(px(13.))
                    .rounded(px(14.))
                    .when(item.gap, |d| d.mt(px(8.)))
                    .when(menu.pick == Some(ix), |d| d.bg(c(t::CHOSEN)))
                    .map(|d| match item.on {
                        true if act == Act::Delete => d.text_color(c(0xff7b80)),
                        true => d,
                        false => d.text_color(c(t::FAINT)),
                    })
                    .child(item.label.clone())
                    .child(div().text_size(px(12.)).text_color(c(if item.on { t::GREY } else { t::FAINT })).child(item.key))
                    .when(item.on, |d| {
                        d.hover(|s| s.bg(c(t::HOVER))).on_click(cx.listener(move |f, _, window, cx| f.picked(act, window, cx)))
                    })
            }));
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .on_mouse_down(MouseButton::Left, cx.listener(close))
                .on_mouse_down(MouseButton::Right, cx.listener(close))
                .child(anchored().position(menu.at).snap_to_window_with_margin(px(10.)).child(card)),
        )
    }

    fn confirm_card(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let (question, more, yes) = self.confirm.as_ref()?.text();
        let choice = |id: &'static str, label: &'static str, red: bool| {
            let (back, over) = if red { (0xc93945, 0xd94652) } else { (t::CHOSEN, 0x353131) };
            words(id, label, over)
                .h(px(38.))
                .px(px(20.))
                .rounded(px(19.))
                .font_weight(FontWeight::SEMIBOLD)
                .bg(c(back))
                .text_color(c(0xffffff))
        };
        Some(
            div().id("ask-shade").absolute().inset_0().occlude().bg(t::shade()).flex().items_center().justify_center().child(
                div()
                    .id("ask")
                    .role(Role::AlertDialog)
                    .aria_label(question.clone())
                    .w(px(420.))
                    .p(px(24.))
                    .rounded(px(26.))
                    .bg(c(t::RAISED))
                    .border_1()
                    .border_color(c(0x353131))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(div().text_size(px(16.)).line_height(px(22.)).font_weight(FontWeight::SEMIBOLD).child(question))
                    .child(div().text_color(c(t::GREY)).child(more))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(8.))
                            .pt(px(14.))
                            .child(choice("no", "Cancel", false).on_click(cx.listener(|f, _, _, cx| f.answer(false, cx))))
                            .child(choice("yes", yes, true).on_click(cx.listener(|f, _, _, cx| f.answer(true, cx)))),
                    ),
            ),
        )
    }

    // ---- settings ----

    fn settings_card(&self, cx: &mut Context<Self>) -> impl IntoElement {
        type Flip = fn(&mut flow_core::settings::Settings);
        let row = |id: &'static str, name: &'static str, more: &'static str, on: bool, flip: Flip| {
            div()
                .id(id)
                .role(Role::Switch)
                .aria_label(name)
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .flex()
                .items_center()
                .gap(px(20.))
                .px(px(16.))
                .py(px(12.))
                .rounded(px(18.))
                .hover(|s| s.bg(c(t::HOVER)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(div().font_weight(FontWeight::MEDIUM).child(name))
                        .child(div().text_size(px(12.)).text_color(c(t::GREY)).child(more)),
                )
                .child(
                    div()
                        .w(px(40.))
                        .h(px(24.))
                        .p(px(3.))
                        .flex_none()
                        .rounded(px(12.))
                        .flex()
                        .bg(c(if on { t::RED } else { 0x3a3636 }))
                        .when(on, |d| d.justify_end())
                        .child(div().size(px(18.)).rounded(px(9.)).bg(c(0xffffff))),
                )
                .on_click(cx.listener(move |f, _, _, cx| f.change(cx, flip)))
        };
        let close = cx.listener(|f: &mut Self, _: &MouseDownEvent, _, cx| {
            f.settings_open = false;
            cx.notify();
        });
        let speed = self.took.map_or(String::new(), |t| format!("  ·  last folder opened in {:.1} ms", t.as_secs_f64() * 1000.));
        div()
            .id("shade")
            .absolute()
            .inset_0()
            .occlude()
            .bg(t::shade())
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, close)
            .child(
                div()
                    .id("card")
                    .role(Role::Dialog)
                    .aria_label("Settings")
                    .w(px(460.))
                    .p(px(10.))
                    .rounded(px(26.))
                    .bg(c(t::RAISED))
                    .border_1()
                    .border_color(c(0x353131))
                    .flex()
                    .flex_col()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .pl(px(16.))
                            .pr(px(4.))
                            .py(px(4.))
                            .child(div().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).child("Settings"))
                            .child(button("close-settings", "close", "Close settings", true).on_click(cx.listener(|f, _, _, cx| {
                                f.settings_open = false;
                                cx.notify();
                            }))),
                    )
                    .child(row(
                        "set-preview",
                        "Preview panel",
                        "Opens when you select a picture or text file.",
                        self.settings.preview,
                        |s| s.preview = !s.preview,
                    ))
                    .child(row(
                        "set-hidden",
                        "Hidden files",
                        "Show files and folders that Windows hides.",
                        self.settings.show_hidden,
                        |s| s.show_hidden = !s.show_hidden,
                    ))
                    .child(row(
                        "set-tabs",
                        "Reopen tabs",
                        "Start with the tabs that were open last time.",
                        self.settings.restore_tabs,
                        |s| s.restore_tabs = !s.restore_tabs,
                    ))
                    .child(
                        div()
                            .px(px(16.))
                            .pt(px(10.))
                            .pb(px(8.))
                            .text_size(px(12.))
                            .text_color(c(t::GREY))
                            .child(format!("Flow {}{speed}", env!("CARGO_PKG_VERSION"))),
                    ),
            )
    }
}

/// Hears the mouse wherever it is while something is being pulled, also outside the window.
fn follow(flow: Entity<Flow>) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            let up = flow.clone();
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    flow.update(cx, |f, cx| {
                        f.drag_bar(e, cx);
                        f.move_band(e, cx);
                    });
                }
            });
            window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                    up.update(cx, |f, cx| {
                        f.grip = false;
                        f.end_band(cx);
                        if f.bar.take().is_some() {
                            cx.notify();
                        }
                    });
                }
            });
        },
    )
    .absolute()
    .size_0()
}

/// Where the entries are, for a list this wide.
pub fn measures(view: View, columns: usize, wide: f32) -> Grid {
    match view {
        View::List => Grid { columns: 1, left: 8., wide: wide - 16., high: ROW, gap_x: 0., gap_y: 0. },
        View::Grid => {
            let n = columns.max(1) as f32;
            Grid { columns, left: 14., wide: (wide - 28. - 8. * (n - 1.)) / n, high: CELL_HIGH - 8., gap_x: 8., gap_y: 8. }
        }
    }
}

/// Dates and types give way to names when there is little room.
fn shown_columns(wide: f32) -> (bool, bool) {
    (wide > 470., wide > 640.)
}
