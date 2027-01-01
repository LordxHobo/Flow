//! The windows for settings and for what is new, and the word that an update is ready.
use crate::app::Flow;
use crate::theme::{self as t, c};
use crate::update::{self, Update, Why};
use crate::view::{button, dot, small};
use flow_core::news::{self, News};
use flow_core::settings::Settings;
use gpui::prelude::FluentBuilder as _;
use gpui::*;
use std::sync::atomic::Ordering::Relaxed;

type Flip = fn(&mut Settings);
type Act = fn(&mut Flow, &mut Context<Flow>);

/// Dark around it; a click there closes it.
fn over(id: &'static str, close: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static) -> Stateful<Div> {
    div()
        .id(id)
        .absolute()
        .inset_0()
        .occlude()
        .bg(t::shade())
        .flex()
        .items_center()
        .justify_center()
        .on_mouse_down(MouseButton::Left, close)
}
fn card(name: &'static str, window: &Window) -> Stateful<Div> {
    div()
        .id(name)
        .role(Role::Dialog)
        .aria_label(name)
        .w(px(500.))
        .max_h(window.viewport_size().height - px(48.))
        .p(px(10.))
        .rounded(px(26.))
        .bg(c(t::RAISED))
        .border_1()
        .border_color(c(0x353131))
        .flex()
        .flex_col()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}
fn head(name: &'static str, close: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .pl(px(16.))
        .pr(px(4.))
        .py(px(4.))
        .child(div().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).child(name))
        .child(button("close-card", "close", "Close", true).on_click(close))
}
fn section(name: &'static str) -> Div {
    div().px(px(16.)).pt(px(14.)).pb(px(4.)).text_size(px(12.)).text_color(c(t::GREY)).child(name)
}
fn words(name: impl IntoElement, more: impl IntoElement) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(3.))
        .child(div().font_weight(FontWeight::MEDIUM).child(name))
        .child(div().text_size(px(12.)).text_color(c(t::GREY)).child(more))
}
fn line() -> Div {
    div().flex().items_center().gap(px(20.)).px(px(16.)).py(px(10.)).rounded(px(18.))
}

impl Flow {
    fn switch(&self, name: &'static str, more: &'static str, on: bool, flip: Flip, cx: &mut Context<Self>) -> impl IntoElement {
        line()
            .id(name)
            .role(Role::Switch)
            .aria_label(name)
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .hover(|s| s.bg(c(t::HOVER)))
            .child(words(name, more))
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
    }
    /// One of two.
    fn pick(
        &self,
        name: &'static str,
        more: &'static str,
        both: [(&'static str, bool, Flip); 2],
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        line().child(words(name, more)).child(div().flex().flex_none().p(px(3.)).rounded(px(15.)).bg(c(0x211f1f)).children(both.map(
            |(label, on, set)| {
                div()
                    .id(label)
                    .role(Role::RadioButton)
                    .aria_label(label)
                    .aria_toggled(if on { Toggled::True } else { Toggled::False })
                    .px(px(12.))
                    .py(px(4.))
                    .rounded(px(12.))
                    .text_size(px(12.))
                    .text_color(c(if on { t::TEXT } else { t::GREY }))
                    .when(on, |d| d.bg(c(0x3a3636)))
                    .when(!on, |d| d.hover(|s| s.text_color(c(t::TEXT))))
                    .child(label)
                    .on_click(cx.listener(move |f, _, _, cx| f.change(cx, set)))
            },
        )))
    }

    pub fn settings_card(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = &self.settings;
        let speed = self.took.map_or(String::new(), |t| format!("The last folder opened in {:.1} ms", t.as_secs_f64() * 1000.));
        over(
            "settings-shade",
            cx.listener(|f: &mut Self, _: &MouseDownEvent, _, cx| {
                f.settings_open = false;
                cx.notify();
            }),
        )
        .child(
            card("Settings", window)
                .child(head(
                    "Settings",
                    cx.listener(|f, _, _, cx| {
                        f.settings_open = false;
                        cx.notify();
                    }),
                ))
                .child(
                    div()
                        .id("settings-list")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(section("General"))
                        .child(self.switch(
                            "Preview panel",
                            "Opens when you select something it can show.",
                            s.preview,
                            |s| s.preview = !s.preview,
                            cx,
                        ))
                        .child(self.switch(
                            "Reopen tabs",
                            "Start with the tabs that were open last time.",
                            s.restore_tabs,
                            |s| s.restore_tabs = !s.restore_tabs,
                            cx,
                        ))
                        .child(self.pick(
                            "New tabs",
                            "The folder a new tab starts in.",
                            [("Home", !s.tab_here, |s| s.tab_here = false), ("Current folder", s.tab_here, |s| s.tab_here = true)],
                            cx,
                        ))
                        .child(self.switch(
                            "Ask before deleting",
                            "Deleted files go to the Recycle Bin either way.",
                            s.ask_delete,
                            |s| s.ask_delete = !s.ask_delete,
                            cx,
                        ))
                        .child(section("Files"))
                        .child(self.pick(
                            "Rows",
                            "How close together files are in the list.",
                            [("Normal", !s.compact, |s| s.compact = false), ("Compact", s.compact, |s| s.compact = true)],
                            cx,
                        ))
                        .child(self.switch(
                            "Folders first",
                            "Show folders above files. Off mixes them.",
                            !s.order.mixed,
                            |s| s.order.mixed = !s.order.mixed,
                            cx,
                        ))
                        .child(self.switch(
                            "File extensions",
                            "Show the end of file names, such as .txt or .png.",
                            s.endings,
                            |s| s.endings = !s.endings,
                            cx,
                        ))
                        .child(self.switch(
                            "Hidden files",
                            "Show files and folders that Windows hides.",
                            s.show_hidden,
                            |s| s.show_hidden = !s.show_hidden,
                            cx,
                        ))
                        .child(section("Updates"))
                        .child(self.switch(
                            "Update automatically",
                            "Download new versions in the background.",
                            s.updates,
                            |s| s.updates = !s.updates,
                            cx,
                        ))
                        .child(self.update_line(cx))
                        .when(!speed.is_empty(), |d| {
                            d.child(div().px(px(16.)).pt(px(8.)).pb(px(8.)).text_size(px(12.)).text_color(c(t::FAINT)).child(speed))
                        }),
                ),
        )
    }

    fn update_line(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (state, act): (String, Option<(&'static str, Act)>) = match &self.update {
            Update::Idle => ("".into(), Some(("Check now", |f, cx| f.look_for_update(true, cx)))),
            Update::Newest => ("You have the newest version.".into(), Some(("Check now", |f, cx| f.look_for_update(true, cx)))),
            Update::Asking => ("Checking for updates…".into(), None),
            Update::Fetching(v, part) => (format!("Downloading {v}  ·  {}%", part.load(Relaxed)), None),
            Update::Ready(v) => (format!("{v} is ready. Restart to use it."), Some(("Restart", |f, cx| f.take_over(cx)))),
            Update::Failed(Why::Away) => {
                ("Couldn't reach GitHub. Are you online?".into(), Some(("Try again", |f, cx| f.look_for_update(true, cx))))
            }
            Update::Failed(Why::Broken) => {
                ("The download was damaged, so nothing changed.".into(), Some(("Try again", |f, cx| f.look_for_update(true, cx))))
            }
            Update::Failed(Why::Denied) => {
                ("Flow can't change the folder it's in.".into(), Some(("Get it yourself", |_, cx| cx.open_url(update::PAGE))))
            }
        };
        let version = format!("Flow {}", update::this_version());
        line()
            .child(if state.is_empty() { div().flex_1().font_weight(FontWeight::MEDIUM).child(version) } else { words(version, state) })
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(6.))
                    .child(small("news", "What's new").on_click(cx.listener(|f, _, _, cx| {
                        f.news = news::parse(crate::NEWS);
                        cx.notify();
                    })))
                    .children(act.map(|(label, act)| small("update", label).on_click(cx.listener(move |f, _, _, cx| act(f, cx))))),
            )
    }

    /// At the bottom, when there is something to restart for.
    pub fn update_pill(&self, pill: Div, cx: &mut Context<Self>) -> Option<Div> {
        let Update::Ready(v) = &self.update else { return None };
        if self.update_hidden {
            return None;
        }
        Some(
            pill.pr(px(6.))
                .child(dot(true))
                .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(format!("Flow {v} is ready")))
                .child(
                    div().flex().gap(px(2.)).child(small("restart", "Restart").on_click(cx.listener(|f, _, _, cx| f.take_over(cx)))).child(
                        small("later", "Later").text_color(c(t::GREY)).on_click(cx.listener(|f, _, _, cx| {
                            f.update_hidden = true;
                            cx.notify();
                        })),
                    ),
                ),
        )
    }

    pub fn news_card(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let one = |n: &News| {
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .px(px(16.))
                .pt(px(10.))
                .pb(px(16.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(dot(n.version == env!("CARGO_PKG_VERSION")))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(format!("Flow {}", n.version)))
                        .child(div().text_color(c(t::GREY)).child(n.date.clone())),
                )
                .children(n.points.iter().map(|(name, more)| {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(div().font_weight(FontWeight::MEDIUM).child(name.clone()))
                        .child(div().text_color(c(t::GREY)).child(more.clone()))
                }))
        };
        over(
            "news-shade",
            cx.listener(|f: &mut Self, _: &MouseDownEvent, _, cx| {
                f.news.clear();
                cx.notify();
            }),
        )
        .child(
            card("What's new", window)
                .child(head(
                    "What's new",
                    cx.listener(|f, _, _, cx| {
                        f.news.clear();
                        cx.notify();
                    }),
                ))
                .child(div().id("news-list").flex_1().min_h_0().overflow_y_scroll().children(self.news.iter().map(one))),
        )
    }
}
