//! The Text tool: click to place text or to edit existing text, then type.

use super::{Editor, Mode, Outcome};
use crate::canvas::Canvas;
use eframe::egui::{self, Color32, Key, Painter, Stroke};
use rgdraw_core::edit;
use rgdraw_core::kurbo::Point;
use rgdraw_core::model::*;
use rgdraw_core::{Color, Document};
use rgdraw_render::text;

/// Byte offset in the joined text (lines separated by '\n') -> (line, offset).
fn split_caret(t: &Text, caret: usize) -> (usize, usize) {
    let mut rest = caret;
    for (i, l) in t.lines.iter().enumerate() {
        if rest <= l.len() {
            return (i, rest);
        }
        rest -= l.len() + 1;
    }
    let last = t.lines.len().saturating_sub(1);
    (last, t.lines.get(last).map_or(0, |l| l.len()))
}

fn join_caret(t: &Text, line: usize, off: usize) -> usize {
    t.lines.iter().take(line).map(|l| l.len() + 1).sum::<usize>() + off
}

impl Editor {
    pub fn is_editing_text(&self) -> bool {
        matches!(self.mode, Mode::EditingText { .. })
    }

    /// The text symbol being edited.
    pub fn editing_symbol(&self) -> Option<usize> {
        match self.mode {
            Mode::EditingText { sym, .. } => Some(sym),
            _ => None,
        }
    }

    /// End text editing. Text left empty is removed. Returns true if the document changed.
    pub fn finish_text(&mut self, doc: &mut Document) -> bool {
        let Mode::EditingText { sym, .. } = std::mem::replace(&mut self.mode, Mode::Idle) else { return false };
        let empty = matches!(doc.symbols.get(sym).map(|s| &s.kind), Some(SymbolKind::Text(t)) if t.lines.iter().all(|l| l.is_empty()));
        if empty {
            doc.symbols.remove(sym);
            self.selection.clear();
            return true;
        }
        self.selection = vec![sym];
        false
    }

    /// Clicks in a row at the same spot: 1, 2 (double) or 3 (triple); 0 if this
    /// frame has no click. Each click must come within 0.5 s and 5 px of the last.
    fn click_count(&mut self, ui: &egui::Ui, resp: &egui::Response) -> u32 {
        if !resp.clicked() {
            return 0;
        }
        let now = ui.input(|i| i.time);
        let pointer = resp.interact_pointer_pos();
        let n = match (self.last_click, pointer) {
            (Some((lp, lt, n)), Some(p)) if now - lt < 0.5 && (p - lp).length() < 5.0 => n + 1,
            _ => 1,
        };
        // After a triple click the next click starts again.
        self.last_click = if n >= 3 { None } else { pointer.map(|p| (p, now, n)) };
        n
    }

    /// Select tool: double-clicking text edits it with the word under the pointer
    /// selected (a third click selects all of it), and switches to the Text tool.
    /// Returns true if it did.
    pub(super) fn edit_text_on_double_click(
        &mut self,
        ui: &egui::Ui,
        resp: &egui::Response,
        doc: &Document,
        page: Option<Point>,
        tol: f64,
        out: &mut Outcome,
    ) -> bool {
        if self.click_count(ui, resp) != 2 {
            return false;
        }
        let Some(p) = page else { return false };
        let Some(i) = edit::hit_test(doc, p, tol) else { return false };
        let SymbolKind::Text(t) = &doc.symbols[i].kind else { return false };
        let s = t.joined();
        let (lo, hi) = word_at(&s, Self::caret_at(doc, i, p).unwrap_or(0));
        self.selection = vec![i];
        self.mode = Mode::EditingText { sym: i, caret: hi, anchor: lo, recorded: false };
        out.tool = Some(crate::tools::Tool::Text);
        true
    }

    /// The caret position in text symbol `i` nearest to page point `p`.
    fn caret_at(doc: &Document, i: usize, p: Point) -> Option<usize> {
        let s = doc.symbols.get(i)?;
        let SymbolKind::Text(t) = &s.kind else { return None };
        let (line, off) = text::layout(t).hit(s.transform.inverse() * p);
        Some(join_caret(t, line, off))
    }

    /// Is page point `p` on text symbol `i`?
    fn on_text(doc: &Document, i: usize, p: Point, tol: f64) -> bool {
        doc.symbols.get(i).is_some_and(|s| {
            matches!(s.kind, SymbolKind::Text(_)) && edit::symbol_hit(s, rgdraw_core::kurbo::Affine::IDENTITY, p, tol)
        })
    }

    /// Clicks and drags on the canvas with the Text tool.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn text_tool(
        &mut self,
        ui: &egui::Ui,
        resp: &egui::Response,
        doc: &mut Document,
        press: Option<Point>,
        page: Option<Point>,
        mods: egui::Modifiers,
        tol: f64,
        style: &Style,
        font: &Font,
        align: TextAlign,
        out: &mut Outcome,
    ) {
        let clicks = self.click_count(ui, resp);
        if resp.clicked() {
            let Some(p) = page else { return };
            // In the text being edited: double-click selects a word, triple-click
            // all of it, Shift+click extends the selection, a click moves the caret.
            if let Mode::EditingText { sym, .. } = self.mode {
                if Self::on_text(doc, sym, p, tol) {
                    let joined = match &doc.symbols[sym].kind {
                        SymbolKind::Text(t) => t.joined(),
                        _ => String::new(),
                    };
                    let hit = Self::caret_at(doc, sym, p);
                    if let Mode::EditingText { caret, anchor, .. } = &mut self.mode {
                        if clicks >= 3 {
                            (*anchor, *caret) = (0, joined.len());
                        } else if clicks == 2 {
                            (*anchor, *caret) = word_at(&joined, hit.unwrap_or(*caret));
                        } else if let Some(h) = hit {
                            *caret = h;
                            if !mods.shift {
                                *anchor = h;
                            }
                        }
                    }
                    return;
                }
            }
            if self.finish_text(doc) {
                out.changed = true;
            }
            // Click on existing text: edit it.
            if let Some(i) = edit::hit_test(doc, p, tol) {
                if let Some(c) = Self::caret_at(doc, i, p) {
                    self.selection = vec![i];
                    self.mode = Mode::EditingText { sym: i, caret: c, anchor: c, recorded: false };
                    return;
                }
            }
            // Otherwise start new text with its baseline at the click.
            let at = self.snap_draw(doc, p, None, &[]);
            self.start_text(doc, at, None, style, font, align, out);
        }
        if resp.drag_started_by(egui::PointerButton::Primary) {
            if let Some(from) = press.or(page) {
                let editing = self.editing_symbol();
                let on = editing.filter(|&i| Self::on_text(doc, i, from, tol)).or_else(|| {
                    edit::hit_test(doc, from, tol).filter(|&i| matches!(doc.symbols[i].kind, SymbolKind::Text(_)))
                });
                if let Some(i) = on {
                    // Drag across text to select some of it.
                    let count = doc.symbols.len();
                    if editing != Some(i) && self.finish_text(doc) {
                        out.changed = true;
                    }
                    // finish_text removes the edited text if it was left empty,
                    // which moves later symbols down one.
                    let removed = doc.symbols.len() < count;
                    let i = if removed && editing.is_some_and(|e| e < i) { i - 1 } else { i };
                    let a = Self::caret_at(doc, i, from).unwrap_or(0);
                    let keep = match self.mode {
                        Mode::EditingText { sym, anchor, .. } if sym == i && mods.shift => Some(anchor),
                        _ => None,
                    };
                    let recorded = matches!(self.mode, Mode::EditingText { sym, recorded: true, .. } if sym == i);
                    self.selection = vec![i];
                    self.mode = Mode::EditingText { sym: i, caret: a, anchor: keep.unwrap_or(a), recorded };
                    self.text_drag = true;
                } else {
                    // Drag on empty canvas: a paragraph box (the text wraps at its width).
                    if self.finish_text(doc) {
                        out.changed = true;
                    }
                    let snapped = self.snap_draw(doc, from, None, &[]);
                    self.mode = Mode::TextBox { start: snapped, now: snapped };
                }
            }
        }
        if self.text_drag {
            if let (Mode::EditingText { sym, .. }, Some(p)) = (&self.mode, page) {
                let sym = *sym;
                if let Some(c) = Self::caret_at(doc, sym, p) {
                    if let Mode::EditingText { caret, .. } = &mut self.mode {
                        *caret = c;
                    }
                }
            }
            if !resp.dragged() {
                self.text_drag = false;
            }
        }
        if let Mode::TextBox { start, .. } = self.mode {
            let snapped = page.map(|p| self.snap_draw(doc, p, Some(start), &[]));
            let Mode::TextBox { start, now } = &mut self.mode else { unreachable!() };
            if let Some(q) = snapped {
                *now = q;
            }
            if resp.drag_stopped() {
                let r = rgdraw_core::kurbo::Rect::from_points(*start, *now);
                self.mode = Mode::Idle;
                let x = match align {
                    TextAlign::Left => r.x0,
                    TextAlign::Center => r.center().x,
                    TextAlign::Right => r.x1,
                };
                // First baseline about one ascent below the top of the box.
                let at = Point::new(x, r.y0 + font.size * 0.8);
                let wrap = (r.width() >= 8.0).then_some(r.width());
                self.start_text(doc, at, wrap, style, font, align, out);
            }
        }
        if self.is_editing_text() {
            out.status = Some(
                "Type to edit. Drag or Shift+click to select; double-click: word, triple-click: all; Esc or a click elsewhere finishes"
                    .into(),
            );
        } else if resp.hovered() && out.status.is_none() {
            out.status = Some(
                "Text: click to place text, drag a box for wrapped text, or click (or drag across) existing text to edit it"
                    .into(),
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn start_text(
        &mut self,
        doc: &mut Document,
        at: Point,
        wrap: Option<f64>,
        style: &Style,
        font: &Font,
        align: TextAlign,
        out: &mut Outcome,
    ) {
        let mut t = Text::new(at, "");
        t.font = font.clone();
        t.align = align;
        t.wrap_width = wrap;
        let mut st = style.clone();
        if matches!(st.fill, Fill::None) {
            // Draw's default text colour is black, separate from the fill setting.
            st.fill = Fill::Solid(Color::BLACK);
        }
        st.line = LineStyle::default();
        self.history.record(doc, &self.selection);
        doc.symbols.push(Symbol::new(SymbolKind::Text(t)).with_style(st));
        let i = doc.symbols.len() - 1;
        self.selection = vec![i];
        self.mode = Mode::EditingText { sym: i, caret: 0, anchor: 0, recorded: true };
        out.changed = true;
    }

    /// Typing while editing text. Call each frame instead of the app's shortcuts.
    pub fn text_input(&mut self, ctx: &egui::Context, doc: &mut Document) -> Outcome {
        let mut out = Outcome::default();
        let Mode::EditingText { sym, caret, anchor, recorded } = self.mode else { return out };
        let Some(SymbolKind::Text(t0)) = doc.symbols.get(sym).map(|s| &s.kind) else {
            self.mode = Mode::Idle;
            return out;
        };
        let mut s = t0.lines.join("\n");
        let (mut c, mut a) = (caret.min(s.len()), anchor.min(s.len()));
        let before = s.clone();
        let mut finish = false;
        let lay = text::layout(t0);
        let events = ctx.input(|i| i.events.clone());
        for ev in events {
            match ev {
                egui::Event::Text(txt) | egui::Event::Ime(egui::ImeEvent::Commit(txt)) => {
                    let txt: String = txt.chars().filter(|ch| !ch.is_control()).collect();
                    replace(&mut s, &mut c, &mut a, &txt);
                }
                egui::Event::Paste(txt) => replace(&mut s, &mut c, &mut a, &clean_paste(&txt)),
                egui::Event::Copy => copy(ctx, &s, c, a),
                egui::Event::Cut => {
                    copy(ctx, &s, c, a);
                    replace(&mut s, &mut c, &mut a, "");
                }
                egui::Event::Key { key, pressed: true, modifiers: m, .. } => {
                    let word = m.command || m.alt;
                    // Move the caret; Shift keeps the anchor (extends the selection).
                    let go = |to: usize, c: &mut usize, a: &mut usize| {
                        *c = to;
                        if !m.shift {
                            *a = to;
                        }
                    };
                    let (lo, hi) = (a.min(c), a.max(c));
                    match key {
                        Key::Enter => replace(&mut s, &mut c, &mut a, "\n"),
                        Key::Delete if m.shift => {
                            // Shift+Del: Draw 3's Cut.
                            copy(ctx, &s, c, a);
                            replace(&mut s, &mut c, &mut a, "");
                        }
                        Key::Insert if m.shift => replace(&mut s, &mut c, &mut a, &clean_paste(&system_text())),
                        Key::Insert if m.ctrl => copy(ctx, &s, c, a),
                        Key::C if m.command => copy(ctx, &s, c, a),
                        Key::X if m.command => {
                            copy(ctx, &s, c, a);
                            replace(&mut s, &mut c, &mut a, "");
                        }
                        Key::V if m.command => replace(&mut s, &mut c, &mut a, &clean_paste(&system_text())),
                        Key::A if m.command => (a, c) = (0, s.len()),
                        Key::Backspace | Key::Delete if lo != hi => replace(&mut s, &mut c, &mut a, ""),
                        Key::Backspace if c > 0 => {
                            let from = if word { word_left(&s, c) } else { prev_char(&s, c) };
                            s.replace_range(from..c, "");
                            (c, a) = (from, from);
                        }
                        Key::Delete if c < s.len() => {
                            let to = if word { word_right(&s, c) } else { next_char(&s, c) };
                            s.replace_range(c..to, "");
                            a = c;
                        }
                        // Without Shift, Left/Right first collapse a selection to its end.
                        Key::ArrowLeft if lo != hi && !m.shift => (c, a) = (lo, lo),
                        Key::ArrowRight if lo != hi && !m.shift => (c, a) = (hi, hi),
                        Key::ArrowLeft => go(if word { word_left(&s, c) } else { prev_char(&s, c) }, &mut c, &mut a),
                        Key::ArrowRight => go(if word { word_right(&s, c) } else { next_char(&s, c) }, &mut c, &mut a),
                        Key::Home => {
                            go(if m.command { 0 } else { s[..c].rfind('\n').map_or(0, |i| i + 1) }, &mut c, &mut a)
                        }
                        Key::End => go(
                            if m.command { s.len() } else { s[c..].find('\n').map_or(s.len(), |i| c + i) },
                            &mut c,
                            &mut a,
                        ),
                        Key::ArrowUp | Key::ArrowDown if s == before => {
                            // Move between visual (wrapped) lines, keeping the caret's x.
                            let (para, off) = split_caret(t0, c);
                            if let (Some(li), Some((p, _))) = (lay.line_index(para, off), lay.caret(para, off)) {
                                let target = if key == Key::ArrowUp { li.checked_sub(1) } else { Some(li + 1) };
                                let to = match target.filter(|l| *l < lay.lines.len()) {
                                    Some(l) => {
                                        let (np, no) = lay.hit_line(l, p.x);
                                        join_caret(t0, np, no)
                                    }
                                    // Past the first or last line: to the start or end.
                                    None if key == Key::ArrowUp => 0,
                                    None => s.len(),
                                };
                                go(to, &mut c, &mut a);
                            }
                        }
                        Key::Escape => finish = true,
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        if s != before {
            if !recorded {
                self.history.record(doc, &self.selection);
            }
            if let Some(SymbolKind::Text(t)) = doc.symbols.get_mut(sym).map(|s| &mut s.kind) {
                t.lines = s.split('\n').map(str::to_owned).collect();
            }
            out.changed = true;
            self.mode = Mode::EditingText { sym, caret: c, anchor: a, recorded: true };
        } else {
            self.mode = Mode::EditingText { sym, caret: c, anchor: a, recorded };
        }
        if finish && self.finish_text(doc) {
            out.changed = true;
        }
        out
    }

    /// Text box and blinking caret.
    pub(super) fn paint_text_caret(&self, painter: &Painter, canvas: &Canvas, doc: &Document) {
        let Mode::EditingText { sym, caret, anchor, .. } = self.mode else { return };
        let Some(s) = doc.symbols.get(sym) else { return };
        let SymbolKind::Text(t) = &s.kind else { return };
        let lay = text::layout(t);
        let m = s.transform;
        let b = lay.bounds;
        let corners = [
            Point::new(b.x0, b.y0),
            Point::new(b.x1, b.y0),
            Point::new(b.x1, b.y1),
            Point::new(b.x0, b.y1),
            Point::new(b.x0, b.y0),
        ];
        let pts: Vec<egui::Pos2> = corners.iter().map(|p| canvas.to_screen(m * *p)).collect();
        painter.extend(egui::Shape::dashed_line(&pts, Stroke::new(1.0, Color32::from_rgb(0, 100, 220)), 3.0, 3.0));
        let (lo, hi) = (anchor.min(caret), anchor.max(caret));
        if lo != hi {
            let fill = Color32::from_rgba_unmultiplied(0, 110, 230, 70);
            for quad in selection_quads(t, &lay, lo, hi) {
                let q: Vec<egui::Pos2> = quad.iter().map(|p| canvas.to_screen(m * *p)).collect();
                painter.add(egui::Shape::convex_polygon(q, fill, Stroke::NONE));
            }
            return;
        }
        let time = painter.ctx().input(|i| i.time);
        if (time * 2.0) as i64 % 2 == 0 {
            let (para, off) = split_caret(t, caret);
            if let Some((p, up)) = lay.caret(para, off) {
                let top = canvas.to_screen(m * (p + up * lay.ascent));
                let bottom = canvas.to_screen(m * (p - up * lay.descent));
                painter.line_segment([top, bottom], Stroke::new(1.5, Color32::BLACK));
            }
        }
        painter.ctx().request_repaint_after(std::time::Duration::from_millis(500));
    }
}

fn prev_char(s: &str, c: usize) -> usize {
    s[..c].char_indices().last().map_or(0, |(i, _)| i)
}

fn next_char(s: &str, c: usize) -> usize {
    s[c..].char_indices().nth(1).map_or(s.len(), |(i, _)| c + i)
}

fn is_word(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '\''
}

/// Start of the word before `c` (skipping spaces and punctuation first).
fn word_left(s: &str, c: usize) -> usize {
    let mut chars = s[..c].char_indices().rev().peekable();
    while chars.peek().is_some_and(|(_, ch)| !is_word(*ch)) {
        chars.next();
    }
    let mut at = chars.peek().map_or(0, |(i, _)| *i);
    for (i, ch) in chars {
        if !is_word(ch) {
            break;
        }
        at = i;
    }
    at
}

/// End of the word after `c` (skipping spaces and punctuation first).
fn word_right(s: &str, c: usize) -> usize {
    let mut chars = s[c..].char_indices().map(|(i, ch)| (c + i, ch)).peekable();
    while chars.peek().is_some_and(|(_, ch)| !is_word(*ch)) {
        chars.next();
    }
    for (i, ch) in chars {
        if !is_word(ch) {
            return i;
        }
    }
    s.len()
}

/// What a character counts as when double-clicking.
#[derive(PartialEq)]
enum Class {
    Word,
    Space,
    Break,
    Other,
}

fn class(ch: char) -> Class {
    if is_word(ch) {
        Class::Word
    } else if ch == '\n' {
        Class::Break
    } else if ch.is_whitespace() {
        Class::Space
    } else {
        Class::Other
    }
}

/// The word (or run of spaces, or single punctuation mark) at caret `c`, as a
/// (start, end) byte range. A caret just after a word picks that word.
fn word_at(s: &str, c: usize) -> (usize, usize) {
    let c = c.min(s.len());
    let at = s[c..].chars().next();
    let before = s[..c].chars().next_back();
    // Prefer a word on either side of the caret.
    let (pos, ch) = match (at, before) {
        (Some(a), _) if is_word(a) => (c, a),
        (_, Some(b)) if is_word(b) => (c - b.len_utf8(), b),
        (Some(a), _) => (c, a),
        (None, Some(b)) => (c - b.len_utf8(), b),
        (None, None) => return (0, 0),
    };
    let k = class(ch);
    if matches!(k, Class::Break | Class::Other) {
        return (pos, pos + ch.len_utf8());
    }
    let lo = s[..pos].char_indices().rev().take_while(|(_, x)| class(*x) == k).last().map_or(pos, |(i, _)| i);
    let hi = s[pos..].char_indices().find(|(_, x)| class(*x) != k).map_or(s.len(), |(i, _)| pos + i);
    (lo, hi)
}

/// Replace the selection (or insert at the caret) with `txt`.
fn replace(s: &mut String, c: &mut usize, a: &mut usize, txt: &str) {
    let (lo, hi) = ((*a).min(*c), (*a).max(*c));
    s.replace_range(lo..hi, txt);
    *c = lo + txt.len();
    *a = *c;
}

fn copy(ctx: &egui::Context, s: &str, c: usize, a: usize) {
    let (lo, hi) = (a.min(c), a.max(c));
    if lo != hi {
        ctx.copy_text(s[lo..hi].to_owned());
    }
}

/// Text from the system clipboard ("" if none).
fn system_text() -> String {
    arboard::Clipboard::new().and_then(|mut c| c.get_text()).unwrap_or_default()
}

/// Pasted text: line breaks kept (as '\n'), tabs as spaces, other control
/// characters dropped.
fn clean_paste(txt: &str) -> String {
    txt.replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\t', " ")
        .chars()
        .filter(|ch| *ch == '\n' || !ch.is_control())
        .collect()
}

/// Shapes covering the selected text `lo..hi` (joined-text offsets), in the
/// symbol's local coordinates.
fn selection_quads(t: &Text, lay: &text::TextLayout, lo: usize, hi: usize) -> Vec<[Point; 4]> {
    let mut out = Vec::new();
    let (asc, desc) = (lay.ascent, lay.descent);
    if !lay.path_carets.is_empty() {
        // Text on a path: one quad per selected character.
        for w in lay.path_carets.windows(2) {
            let (p, q) = (w[0], w[1]);
            let at = join_caret(t, p.para, p.off);
            if p.para != q.para || at < lo || at >= hi {
                continue;
            }
            let up = |c: &text::PathCaret| rgdraw_core::kurbo::Vec2::new(c.angle.sin(), -c.angle.cos());
            let (up0, up1) = (up(&p), up(&q));
            out.push([p.point + up0 * asc, q.point + up1 * asc, q.point - up1 * desc, p.point - up0 * desc]);
        }
        return out;
    }
    for l in &lay.lines {
        let start = join_caret(t, l.para, l.start);
        let end = start + l.text.len();
        if hi < start || lo > end || (lo == end && hi > end) {
            continue;
        }
        let x_at = |off: usize| l.carets.iter().rev().find(|c| c.0 <= off).map_or(l.x, |c| c.1);
        let x0 = x_at(lo.max(start) - start + l.start);
        let mut x1 = x_at(hi.min(end) - start + l.start);
        // The selection runs on past this line's end: show the line break.
        if hi > end {
            x1 += lay.ascent * 0.3;
        }
        if x1 > x0 {
            let (top, bottom) = (l.baseline - asc, l.baseline + desc);
            out.push([Point::new(x0, top), Point::new(x1, top), Point::new(x1, bottom), Point::new(x0, bottom)]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caret_mapping() {
        let t = Text::new(Point::ORIGIN, "ab\ncde\n");
        assert_eq!(split_caret(&t, 0), (0, 0));
        assert_eq!(split_caret(&t, 2), (0, 2));
        assert_eq!(split_caret(&t, 3), (1, 0));
        assert_eq!(split_caret(&t, 7), (2, 0));
        for c in 0..=7 {
            let (l, o) = split_caret(&t, c);
            assert_eq!(join_caret(&t, l, o), c);
        }
    }

    #[test]
    fn words_and_replacing() {
        let s = "Hello, big world";
        assert_eq!(word_left(s, s.len()), 11);
        assert_eq!(word_left(s, 11), 7);
        assert_eq!(word_left(s, 7), 0);
        assert_eq!(word_right(s, 0), 5);
        assert_eq!(word_right(s, 5), 10);
        assert_eq!(word_right(s, 10), s.len());
        let mut t = String::from(s);
        let (mut c, mut a) = (10, 7); // "big" selected backwards
        replace(&mut t, &mut c, &mut a, "small");
        assert_eq!((t.as_str(), c, a), ("Hello, small world", 12, 12));
        let (mut c, mut a) = (0, t.len());
        replace(&mut t, &mut c, &mut a, "");
        assert_eq!((t.as_str(), c), ("", 0));
        assert_eq!(clean_paste("a\r\nb\tc\u{7}"), "a\nb c");
        assert_eq!((prev_char("aé", 3), next_char("éa", 0)), (1, 2));
    }

    #[test]
    fn double_click_words() {
        let s = "Good morning, everyone\nnext";
        assert_eq!(word_at(s, 7), (5, 12)); // inside "morning"
        assert_eq!(word_at(s, 5), (5, 12)); // at its start
        assert_eq!(word_at(s, 12), (5, 12)); // just after it
        assert_eq!(word_at(s, 13), (13, 14)); // between the comma and the space: the space
        assert_eq!(word_at("a,b", 1).0, 0); // a word beside the caret wins over the comma
        assert_eq!(word_at(s, 4), (0, 4)); // just after "Good"
        assert_eq!(word_at(s, s.len()), (23, 27)); // after the last word
        assert_eq!(word_at("a   b", 2), (1, 4)); // a run of spaces
        assert_eq!(word_at("", 0), (0, 0));
    }

    #[test]
    fn selection_covers_the_right_lines() {
        rgdraw_render::text::install();
        let t = Text::new(Point::new(10.0, 50.0), "abc\ndef");
        let lay = text::layout(&t);
        // "c\nd": end of line 1 (with the break shown) and start of line 2.
        let q = selection_quads(&t, &lay, 2, 5);
        assert_eq!(q.len(), 2);
        assert!(q[0][1].x > q[0][0].x && q[1][1].x > q[1][0].x);
        assert!(q[1][0].y > q[0][0].y);
        assert!(selection_quads(&t, &lay, 1, 1).is_empty());
    }
}
