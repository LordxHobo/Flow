//! A line of text to type in. After the `input` example of GPUI (Apache-2.0).
use crate::theme::{self as t, c};
use gpui::*;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Typed {
    Changed,
    Enter,
    Escape,
    Up,
    Down,
    Tab,
    /// Something else has the keyboard now.
    Left,
}

pub struct Field {
    focus: FocusHandle,
    text: SharedString,
    selected: Range<usize>,
    /// The caret is at the start of the selection.
    reversed: bool,
    /// What an input method is still composing.
    marked: Option<Range<usize>>,
    line: Option<ShapedLine>,
    bounds: Option<Bounds<Pixels>>,
    /// How far a long text has moved to the left.
    shift: Pixels,
    dragging: bool,
    _blur: Subscription,
}

impl EventEmitter<Typed> for Field {}

impl Field {
    /// With the first `select` bytes selected, and the keyboard.
    pub fn new(text: String, select: usize, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let blur = cx.on_blur(&focus, window, |_, _, cx| cx.emit(Typed::Left));
        Field {
            focus,
            selected: 0..select.min(text.len()),
            text: text.into(),
            reversed: false,
            marked: None,
            line: None,
            bounds: None,
            shift: px(0.),
            dragging: false,
            _blur: blur,
        }
    }
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn set(&mut self, text: String, cx: &mut Context<Self>) {
        self.selected = text.len()..text.len();
        self.text = text.into();
        self.reversed = false;
        self.marked = None;
        cx.notify();
    }

    fn caret(&self) -> usize {
        if self.reversed { self.selected.start } else { self.selected.end }
    }
    fn go(&mut self, to: usize, extend: bool, cx: &mut Context<Self>) {
        if extend {
            let fixed = if self.reversed { self.selected.end } else { self.selected.start };
            self.reversed = to < fixed;
            self.selected = to.min(fixed)..to.max(fixed);
        } else {
            self.selected = to..to;
            self.reversed = false;
        }
        cx.notify();
    }
    fn before(&self, at: usize, word: bool) -> usize {
        if word {
            return self.text[..at].unicode_word_indices().next_back().map_or(0, |(i, _)| i);
        }
        self.text[..at].grapheme_indices(true).next_back().map_or(0, |(i, _)| i)
    }
    fn after(&self, at: usize, word: bool) -> usize {
        if word {
            return self.text[at..].unicode_word_indices().next().map_or(self.text.len(), |(i, w)| at + i + w.len());
        }
        self.text[at..].graphemes(true).next().map_or(at, |g| at + g.len())
    }
    fn replace(&mut self, range: Range<usize>, with: &str, cx: &mut Context<Self>) {
        self.text = format!("{}{with}{}", &self.text[..range.start], &self.text[range.end..]).into();
        let end = range.start + with.len();
        self.selected = end..end;
        self.reversed = false;
        self.marked = None;
        cx.emit(Typed::Changed);
        cx.notify();
    }
    fn index_at(&self, x: Pixels) -> usize {
        match (&self.bounds, &self.line) {
            (Some(b), Some(line)) if !self.text.is_empty() => line.closest_index_for_x(x - b.left() + self.shift).min(self.text.len()),
            _ => 0,
        }
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        // While an input method is composing, the keys are its own.
        if self.marked.is_some() {
            return;
        }
        let k = &event.keystroke;
        let (ctrl, shift) = (k.modifiers.control, k.modifiers.shift);
        let chosen = !self.selected.is_empty();
        match k.key.as_str() {
            "enter" => cx.emit(Typed::Enter),
            "escape" => cx.emit(Typed::Escape),
            "up" => cx.emit(Typed::Up),
            "down" => cx.emit(Typed::Down),
            "tab" if !ctrl => cx.emit(Typed::Tab),
            "left" if chosen && !shift && !ctrl => self.go(self.selected.start, false, cx),
            "right" if chosen && !shift && !ctrl => self.go(self.selected.end, false, cx),
            "left" => self.go(self.before(self.caret(), ctrl), shift, cx),
            "right" => self.go(self.after(self.caret(), ctrl), shift, cx),
            "home" => self.go(0, shift, cx),
            "end" => self.go(self.text.len(), shift, cx),
            "backspace" | "delete" => {
                let at = self.caret();
                let range = match k.key.as_str() {
                    _ if chosen => self.selected.clone(),
                    "backspace" => self.before(at, ctrl)..at,
                    _ => at..self.after(at, ctrl),
                };
                if !range.is_empty() {
                    self.replace(range, "", cx);
                }
            }
            "a" if ctrl && !k.modifiers.alt => {
                self.selected = 0..self.text.len();
                self.reversed = false;
                cx.notify();
            }
            "c" | "x" if ctrl && !k.modifiers.alt => {
                if chosen {
                    cx.write_to_clipboard(ClipboardItem::new_string(self.text[self.selected.clone()].to_string()));
                    if k.key == "x" {
                        self.replace(self.selected.clone(), "", cx);
                    }
                }
            }
            "v" if ctrl && !k.modifiers.alt => {
                if let Some(text) = cx.read_from_clipboard().and_then(|i| i.text()) {
                    // One line is all there is.
                    let text = text.trim_end_matches(['\r', '\n']).replace("\r\n", " ").replace(['\r', '\n'], " ");
                    self.replace(self.selected.clone(), &text, cx);
                }
            }
            // The rest are letters, which come in as text, or keys that mean nothing here.
            _ => return,
        }
        cx.stop_propagation();
    }

    fn to_16(&self, at: usize) -> usize {
        self.text[..at].encode_utf16().count()
    }
    fn from_16(&self, at: usize) -> usize {
        let mut count = 0;
        for (i, ch) in self.text.char_indices() {
            if count >= at {
                return i;
            }
            count += ch.len_utf16();
        }
        self.text.len()
    }
    fn range_from_16(&self, r: &Range<usize>) -> Range<usize> {
        self.from_16(r.start)..self.from_16(r.end)
    }
}

impl EntityInputHandler for Field {
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_16(&r);
        actual.replace(self.to_16(range.start)..self.to_16(range.end));
        Some(self.text[range].to_string())
    }
    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: self.to_16(self.selected.start)..self.to_16(self.selected.end), reversed: self.reversed })
    }
    fn set_selected_text_range(&mut self, r: Range<usize>, _: &mut Window, cx: &mut Context<Self>) {
        self.selected = self.range_from_16(&r);
        self.reversed = false;
        cx.notify();
    }
    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.text.encode_utf16().count())
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|r| self.to_16(r.start)..self.to_16(r.end))
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        cx.notify();
    }
    fn replace_text_in_range(&mut self, r: Option<Range<usize>>, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        let range = r.map(|r| self.range_from_16(&r)).or(self.marked.clone()).unwrap_or(self.selected.clone());
        self.replace(range, text, cx);
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        text: &str,
        select: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = r.map(|r| self.range_from_16(&r)).or(self.marked.clone()).unwrap_or(self.selected.clone());
        let start = range.start;
        self.replace(range, text, cx);
        self.marked = (!text.is_empty()).then(|| start..start + text.len());
        if let Some(select) = select {
            let from = self.to_16(start);
            self.selected = self.range_from_16(&(from + select.start..from + select.end));
        }
    }
    fn bounds_for_range(
        &mut self,
        r: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.range_from_16(&r);
        let line = self.line.as_ref()?;
        let x = |i| bounds.left() - self.shift + line.x_for_index(i);
        Some(Bounds::from_corners(point(x(range.start), bounds.top()), point(x(range.end), bounds.bottom())))
    }
    fn character_index_for_point(&mut self, p: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.to_16(self.index_at(p.x)))
    }
}

impl Focusable for Field {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Field {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("field")
            .role(Role::TextInput)
            .w_full()
            .track_focus(&self.focus)
            .cursor(CursorStyle::IBeam)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|f, e: &MouseDownEvent, window, cx| {
                    window.focus(&f.focus, cx);
                    if e.click_count > 1 {
                        f.selected = 0..f.text.len();
                        f.reversed = false;
                        cx.notify();
                    } else {
                        f.dragging = true;
                        f.go(f.index_at(e.position.x), e.modifiers.shift, cx);
                    }
                    // Not a click on what the field lies on.
                    cx.stop_propagation();
                }),
            )
            .on_mouse_move(cx.listener(|f, e: &MouseMoveEvent, _, cx| {
                if f.dragging && e.pressed_button == Some(MouseButton::Left) {
                    f.go(f.index_at(e.position.x), true, cx);
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|f, _, _, _| f.dragging = false))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|f, _, _, _| f.dragging = false))
            .child(Line(cx.entity()))
    }
}

struct Line(Entity<Field>);
struct Ready {
    line: ShapedLine,
    shift: Pixels,
    caret: Option<PaintQuad>,
    chosen: Option<PaintQuad>,
}

impl Element for Line {
    type RequestLayoutState = ();
    type PrepaintState = Ready;
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Ready {
        let f = self.0.read(cx);
        let style = window.text_style();
        let run =
            |len| TextRun { len, font: style.font(), color: style.color, background_color: None, underline: None, strikethrough: None };
        let runs: Vec<TextRun> = match &f.marked {
            Some(m) => [
                run(m.start),
                TextRun { underline: Some(UnderlineStyle { color: Some(style.color), thickness: px(1.), wavy: false }), ..run(m.len()) },
                run(f.text.len() - m.end),
            ]
            .into_iter()
            .filter(|r| r.len > 0)
            .collect(),
            None => vec![run(f.text.len())],
        };
        let line = window.text_system().shape_line(f.text.clone(), style.font_size.to_pixels(window.rem_size()), &runs, None);
        // The caret stays in sight, and a text that fits does not move at all.
        let caret = line.x_for_index(f.caret());
        let room = bounds.size.width - px(2.);
        let end = line.x_for_index(f.text.len());
        let mut shift = f.shift.min((end - room).max(px(0.)));
        if caret - shift > room {
            shift = caret - room;
        } else if caret < shift {
            shift = caret;
        }
        let x = |i| bounds.left() - shift + line.x_for_index(i);
        let chosen = (!f.selected.is_empty()).then(|| {
            fill(
                Bounds::from_corners(point(x(f.selected.start), bounds.top()), point(x(f.selected.end), bounds.bottom())),
                rgba(0xef546180),
            )
        });
        let caret = f.selected.is_empty().then(|| {
            fill(
                Bounds::new(point(bounds.left() - shift + caret, bounds.top() + px(1.)), size(px(1.5), bounds.size.height - px(2.))),
                c(t::RED),
            )
        });
        Ready { line, shift, caret, chosen }
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        ready: &mut Ready,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.0.read(cx).focus.clone();
        window.handle_input(&focus, ElementInputHandler::new(bounds, self.0.clone()), cx);
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            if let Some(chosen) = ready.chosen.take() {
                window.paint_quad(chosen);
            }
            let _ = ready.line.paint(bounds.origin - point(ready.shift, px(0.)), window.line_height(), TextAlign::Left, None, window, cx);
            if focus.is_focused(window)
                && let Some(caret) = ready.caret.take()
            {
                window.paint_quad(caret);
            }
        });
        let (line, shift) = (ready.line.clone(), ready.shift);
        self.0.update(cx, |f, _| {
            f.line = Some(line);
            f.bounds = Some(bounds);
            f.shift = shift;
        });
    }
}
