use crate::models::{ActiveTool, AnnotationItem, NormRect, QueuedRedaction, RedactionStatus, TextEditItem};
use iced::mouse;
use iced::widget::canvas::{self, Frame, Geometry, Path, Stroke, Text as CanvasText};
use iced::{Color, Point, Rectangle, Renderer, Size, Theme};
use minpdf_ui::widgets::parse_hex_color;

#[derive(Debug, Clone)]
pub enum CanvasAction {
    CommitAnnotation(AnnotationItem),
    AddTextAt { page: usize, x: f32, y: f32 },
    SelectItem(Option<u64>),
    MoveItem { id: u64, dx: f32, dy: f32 },
    EraseAt { page: usize, x: f32, y: f32 },
    CropPage { page: usize, rect: NormRect },
    QueueRedaction { page: usize, rect: NormRect },
    TextDragSelected { page: usize, start: [f32; 2], end: [f32; 2] },
}

pub struct PdfOverlayCanvas<'a> {
    pub page_number: usize,
    pub tool: ActiveTool,
    pub stroke_color: &'a str,
    pub stroke_width: f32,
    pub opacity: f32,
    pub dashed: bool,
    pub is_dark_paper: bool,
    pub selected_id: Option<u64>,
    pub annotations: &'a [AnnotationItem],
    pub text_edits: &'a [TextEditItem],
    pub redaction_queue: &'a [QueuedRedaction],
    pub search_rects: &'a [NormRect],
    pub selection_rects: &'a [NormRect],
}

#[derive(Default)]
pub struct OverlayDragState {
    dragging: bool,
    start: [f32; 2],
    current: [f32; 2],
    ink_points: Vec<[f32; 2]>,
    moving_id: Option<u64>,
    last_pos: [f32; 2],
}

impl<'a> canvas::Program<CanvasAction> for PdfOverlayCanvas<'a> {
    type State = OverlayDragState;

    fn update(
        &self,
        state: &mut Self::State,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<CanvasAction>> {
        let canvas::Event::Mouse(mouse_event) = event else {
            return None;
        };

        let to_norm = |p: Point| -> [f32; 2] {
            [
                ((p.x - bounds.x) / bounds.width.max(1.0)).clamp(0.0, 1.0),
                ((p.y - bounds.y) / bounds.height.max(1.0)).clamp(0.0, 1.0),
            ]
        };

        match mouse_event {
            mouse::Event::ButtonPressed(mouse::Button::Left) => {
                let pos = cursor.position_in(bounds)?;
                let norm = [
                    (pos.x / bounds.width.max(1.0)).clamp(0.0, 1.0),
                    (pos.y / bounds.height.max(1.0)).clamp(0.0, 1.0),
                ];
                state.start = norm;
                state.current = norm;
                state.last_pos = norm;

                match self.tool {
                    ActiveTool::Hand => None,
                    ActiveTool::Select => {
                        if let Some(hit_id) = self.hit_test(norm) {
                            state.moving_id = Some(hit_id);
                            state.dragging = true;
                            Some(canvas::Action::publish(CanvasAction::SelectItem(Some(hit_id))).and_capture())
                        } else {
                            state.moving_id = None;
                            state.dragging = true;
                            Some(canvas::Action::publish(CanvasAction::SelectItem(None)).and_capture())
                        }
                    }
                    ActiveTool::AddText => {
                        Some(canvas::Action::publish(CanvasAction::AddTextAt {
                            page: self.page_number,
                            x: norm[0],
                            y: norm[1],
                        }).and_capture())
                    }
                    ActiveTool::Note => {
                        let ann = AnnotationItem {
                            id: 0,
                            page_number: self.page_number,
                            kind: "note".to_string(),
                            color_hex: "#FDE68A".to_string(),
                            opacity: 0.94,
                            stroke_width: 1.5,
                            dashed: false,
                            rect: Some(NormRect {
                                x: norm[0].clamp(0.02, 0.72),
                                y: norm[1].clamp(0.02, 0.88),
                                w: 0.26,
                                h: 0.085,
                            }),
                            quad_rects: vec![],
                            points: vec![],
                            text: "Ghi chú mới...".to_string(),
                        };
                        Some(canvas::Action::publish(CanvasAction::CommitAnnotation(ann)).and_capture())
                    }
                    ActiveTool::Stamp => {
                        let ann = AnnotationItem {
                            id: 0,
                            page_number: self.page_number,
                            kind: "stamp".to_string(),
                            color_hex: self.stroke_color.to_string(),
                            opacity: 0.92,
                            stroke_width: 2.0,
                            dashed: false,
                            rect: Some(NormRect {
                                x: (norm[0] - 0.12).clamp(0.02, 0.72),
                                y: (norm[1] - 0.03).clamp(0.02, 0.90),
                                w: 0.25,
                                h: 0.055,
                            }),
                            quad_rects: vec![],
                            points: vec![],
                            text: "ĐÃ DUYỆT / APPROVED".to_string(),
                        };
                        Some(canvas::Action::publish(CanvasAction::CommitAnnotation(ann)).and_capture())
                    }
                    ActiveTool::Eraser => {
                        state.dragging = true;
                        Some(canvas::Action::publish(CanvasAction::EraseAt {
                            page: self.page_number,
                            x: norm[0],
                            y: norm[1],
                        }).and_capture())
                    }
                    ActiveTool::Ink => {
                        state.ink_points.clear();
                        state.ink_points.push(norm);
                        state.dragging = true;
                        Some(canvas::Action::capture())
                    }
                    ActiveTool::Highlight
                    | ActiveTool::Underline
                    | ActiveTool::Rect
                    | ActiveTool::Arrow
                    | ActiveTool::Crop
                    | ActiveTool::Redact => {
                        state.dragging = true;
                        Some(canvas::Action::capture())
                    }
                }
            }
            mouse::Event::CursorMoved { position } if state.dragging => {
                let norm = to_norm(*position);
                state.current = norm;
                if let Some(id) = state.moving_id {
                    let dx = norm[0] - state.last_pos[0];
                    let dy = norm[1] - state.last_pos[1];
                    state.last_pos = norm;
                    return Some(canvas::Action::publish(CanvasAction::MoveItem { id, dx, dy }).and_capture());
                }
                if self.tool == ActiveTool::Ink {
                    let push = state
                        .ink_points
                        .last()
                        .map(|p| (p[0] - norm[0]).abs() + (p[1] - norm[1]).abs() > 0.003)
                        .unwrap_or(true);
                    if push {
                        state.ink_points.push(norm);
                    }
                    return Some(canvas::Action::request_redraw().and_capture());
                }
                if self.tool == ActiveTool::Eraser {
                    return Some(canvas::Action::publish(CanvasAction::EraseAt {
                        page: self.page_number,
                        x: norm[0],
                        y: norm[1],
                    }).and_capture());
                }
                Some(canvas::Action::request_redraw().and_capture())
            }
            mouse::Event::ButtonReleased(mouse::Button::Left) if state.dragging => {
                state.dragging = false;
                if state.moving_id.take().is_some() {
                    return Some(canvas::Action::capture());
                }
                let x = state.start[0].min(state.current[0]);
                let y = state.start[1].min(state.current[1]);
                let w = (state.current[0] - state.start[0]).abs();
                let h = (state.current[1] - state.start[1]).abs();

                match self.tool {
                    ActiveTool::Select => {
                        if w + h > 0.012 {
                            Some(canvas::Action::publish(CanvasAction::TextDragSelected {
                                page: self.page_number,
                                start: state.start,
                                end: state.current,
                            }).and_capture())
                        } else {
                            Some(canvas::Action::capture())
                        }
                    }
                    ActiveTool::Highlight | ActiveTool::Underline => {
                        if w > 0.01 && h > 0.006 {
                            let kind = if self.tool == ActiveTool::Underline {
                                "underline"
                            } else {
                                "highlight"
                            };
                            let ann = AnnotationItem {
                                id: 0,
                                page_number: self.page_number,
                                kind: kind.to_string(),
                                color_hex: self.stroke_color.to_string(),
                                opacity: if kind == "highlight" { self.opacity.min(0.45) } else { 0.9 },
                                stroke_width: self.stroke_width,
                                dashed: false,
                                rect: None,
                                quad_rects: vec![NormRect { x, y, w, h }],
                                points: vec![],
                                text: String::new(),
                            };
                            Some(canvas::Action::publish(CanvasAction::CommitAnnotation(ann)).and_capture())
                        } else {
                            Some(canvas::Action::capture())
                        }
                    }
                    ActiveTool::Ink => {
                        let pts = std::mem::take(&mut state.ink_points);
                        if pts.len() >= 2 {
                            let ann = AnnotationItem {
                                id: 0,
                                page_number: self.page_number,
                                kind: "ink".to_string(),
                                color_hex: self.stroke_color.to_string(),
                                opacity: self.opacity,
                                stroke_width: self.stroke_width,
                                dashed: self.dashed,
                                rect: None,
                                quad_rects: vec![],
                                points: pts,
                                text: String::new(),
                            };
                            Some(canvas::Action::publish(CanvasAction::CommitAnnotation(ann)).and_capture())
                        } else {
                            Some(canvas::Action::capture())
                        }
                    }
                    ActiveTool::Rect => {
                        if w > 0.012 && h > 0.012 {
                            let ann = AnnotationItem {
                                id: 0,
                                page_number: self.page_number,
                                kind: "rect".to_string(),
                                color_hex: self.stroke_color.to_string(),
                                opacity: self.opacity,
                                stroke_width: self.stroke_width,
                                dashed: self.dashed,
                                rect: Some(NormRect { x, y, w, h }),
                                quad_rects: vec![],
                                points: vec![],
                                text: String::new(),
                            };
                            Some(canvas::Action::publish(CanvasAction::CommitAnnotation(ann)).and_capture())
                        } else {
                            Some(canvas::Action::capture())
                        }
                    }
                    ActiveTool::Arrow => {
                        if w + h > 0.018 {
                            let ann = AnnotationItem {
                                id: 0,
                                page_number: self.page_number,
                                kind: "arrow".to_string(),
                                color_hex: self.stroke_color.to_string(),
                                opacity: self.opacity,
                                stroke_width: self.stroke_width,
                                dashed: self.dashed,
                                rect: None,
                                quad_rects: vec![],
                                points: vec![state.start, state.current],
                                text: String::new(),
                            };
                            Some(canvas::Action::publish(CanvasAction::CommitAnnotation(ann)).and_capture())
                        } else {
                            Some(canvas::Action::capture())
                        }
                    }
                    ActiveTool::Crop => {
                        if w > 0.15 && h > 0.15 {
                            Some(canvas::Action::publish(CanvasAction::CropPage {
                                page: self.page_number,
                                rect: NormRect { x, y, w, h },
                            }).and_capture())
                        } else {
                            Some(canvas::Action::capture())
                        }
                    }
                    ActiveTool::Redact => {
                        if w > 0.01 && h > 0.008 {
                            Some(canvas::Action::publish(CanvasAction::QueueRedaction {
                                page: self.page_number,
                                rect: NormRect { x, y, w, h },
                            }).and_capture())
                        } else {
                            Some(canvas::Action::capture())
                        }
                    }
                    _ => Some(canvas::Action::capture()),
                }
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        state: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let w = bounds.width;
        let h = bounds.height;

        // 1. Search match highlights
        for r in self.search_rects {
            frame.fill_rectangle(
                Point::new(r.x * w, r.y * h),
                Size::new(r.w * w, r.h * h),
                Color::from_rgba8(0xFB, 0xBF, 0x24, 0.42),
            );
        }

        // 2. Committed annotations
        for ann in self.annotations {
            if ann.page_number != self.page_number {
                continue;
            }
            draw_annotation(&mut frame, w, h, ann, self.is_dark_paper, self.selected_id == Some(ann.id));
        }

        // 3. Committed Vietnamese text edits
        for txt in self.text_edits {
            if txt.page_number != self.page_number {
                continue;
            }
            let c = parse_hex_color(&txt.color_hex);
            let col = Color { a: txt.opacity, ..c };
            let rx = txt.rect.x * w;
            let ry = txt.rect.y * h;
            let rw = txt.rect.w * w;
            let rh = txt.rect.h * h;
            let selected = self.selected_id == Some(txt.id);
            if selected {
                frame.fill_rectangle(
                    Point::new(rx - 4.0, ry - 4.0),
                    Size::new(rw + 8.0, rh + 8.0),
                    Color::from_rgba(0.22, 0.74, 0.97, 0.14),
                );
                frame.stroke(
                    &Path::rectangle(Point::new(rx - 4.0, ry - 4.0), Size::new(rw + 8.0, rh + 8.0)),
                    Stroke::default()
                        .with_color(Color::from_rgb8(0x38, 0xBD, 0xF8))
                        .with_width(1.4),
                );
            }
            let scale = (w / 595.28).max(0.4);
            frame.fill_text(CanvasText {
                content: txt.text.clone(),
                position: Point::new(rx + 4.0, ry + 4.0),
                color: col,
                size: iced::Pixels(txt.font_size * scale),
                font: if txt.mono {
                    iced::Font::MONOSPACE
                } else {
                    iced::Font::DEFAULT
                },
                ..CanvasText::default()
            });
        }

        // 3b. Queued True PII Redaction regions (previewed cleanly before permanent stream purge)
        for red in self.redaction_queue {
            if red.page_number != self.page_number || red.status != RedactionStatus::Queued {
                continue;
            }
            let rx = red.rect.x * w;
            let ry = red.rect.y * h;
            let rw = red.rect.w * w;
            let rh = red.rect.h * h;
            frame.fill_rectangle(
                Point::new(rx, ry),
                Size::new(rw, rh),
                Color::from_rgba8(0x0B, 0x10, 0x1E, 0.78),
            );
            frame.stroke(
                &Path::rectangle(Point::new(rx, ry), Size::new(rw, rh)),
                Stroke::default()
                    .with_color(Color::from_rgb8(0xF4, 0x3F, 0x5E))
                    .with_width(1.6),
            );
            frame.fill_text(CanvasText {
                content: red.label.clone(),
                position: Point::new(rx + 4.0, ry + (rh * 0.25).min(6.0)),
                color: Color::from_rgb8(0xFB, 0x71, 0x85),
                size: iced::Pixels(10.5),
                font: iced::Font::MONOSPACE,
                ..CanvasText::default()
            });
        }

        // 4. Live text selection overlay
        for r in self.selection_rects {
            frame.fill_rectangle(
                Point::new(r.x * w, r.y * h),
                Size::new(r.w * w, r.h * h),
                Color::from_rgba8(0x38, 0xBD, 0xF8, 0.34),
            );
        }

        // 5. In-progress drag draft
        if state.dragging && state.moving_id.is_none() {
            let x = state.start[0].min(state.current[0]) * w;
            let y = state.start[1].min(state.current[1]) * h;
            let rw = (state.current[0] - state.start[0]).abs() * w;
            let rh = (state.current[1] - state.start[1]).abs() * h;
            let col = parse_hex_color(self.stroke_color);
            match self.tool {
                ActiveTool::Ink if state.ink_points.len() >= 2 => {
                    let path = Path::new(|b| {
                        b.move_to(Point::new(state.ink_points[0][0] * w, state.ink_points[0][1] * h));
                        for pt in &state.ink_points[1..] {
                            b.line_to(Point::new(pt[0] * w, pt[1] * h));
                        }
                    });
                    frame.stroke(&path, Stroke::default().with_color(col).with_width(self.stroke_width));
                }
                ActiveTool::Rect | ActiveTool::Highlight | ActiveTool::Crop => {
                    frame.fill_rectangle(
                        Point::new(x, y),
                        Size::new(rw, rh),
                        Color { a: 0.24, ..col },
                    );
                    frame.stroke(
                        &Path::rectangle(Point::new(x, y), Size::new(rw, rh)),
                        Stroke::default().with_color(col).with_width(1.6),
                    );
                }
                ActiveTool::Redact => {
                    let red = Color::from_rgb8(0xF4, 0x3F, 0x5E);
                    frame.fill_rectangle(
                        Point::new(x, y),
                        Size::new(rw, rh),
                        Color::from_rgba8(0x0F, 0x17, 0x2A, 0.65),
                    );
                    frame.stroke(
                        &Path::rectangle(Point::new(x, y), Size::new(rw, rh)),
                        Stroke::default().with_color(red).with_width(1.8),
                    );
                }
                ActiveTool::Arrow => {
                    let p0 = Point::new(state.start[0] * w, state.start[1] * h);
                    let p1 = Point::new(state.current[0] * w, state.current[1] * h);
                    frame.stroke(&Path::line(p0, p1), Stroke::default().with_color(col).with_width(self.stroke_width));
                }
                _ => {}
            }
        }

        vec![frame.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        _state: &Self::State,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if !cursor.is_over(bounds) {
            return mouse::Interaction::default();
        }
        match self.tool {
            ActiveTool::Hand => mouse::Interaction::Grab,
            ActiveTool::Select => mouse::Interaction::Text,
            ActiveTool::AddText => mouse::Interaction::Text,
            _ => mouse::Interaction::Crosshair,
        }
    }
}

impl<'a> PdfOverlayCanvas<'a> {
    fn hit_test(&self, p: [f32; 2]) -> Option<u64> {
        for txt in self.text_edits.iter().rev() {
            if txt.page_number == self.page_number
                && p[0] >= txt.rect.x
                && p[0] <= txt.rect.x + txt.rect.w
                && p[1] >= txt.rect.y
                && p[1] <= txt.rect.y + txt.rect.h
            {
                return Some(txt.id);
            }
        }
        for ann in self.annotations.iter().rev() {
            if ann.page_number != self.page_number {
                continue;
            }
            if let Some(r) = &ann.rect {
                if p[0] >= r.x && p[0] <= r.x + r.w && p[1] >= r.y && p[1] <= r.y + r.h {
                    return Some(ann.id);
                }
            }
            for r in &ann.quad_rects {
                if p[0] >= r.x && p[0] <= r.x + r.w && p[1] >= r.y && p[1] <= r.y + r.h {
                    return Some(ann.id);
                }
            }
        }
        None
    }
}

fn draw_annotation(
    frame: &mut Frame,
    w: f32,
    h: f32,
    ann: &AnnotationItem,
    is_dark_paper: bool,
    selected: bool,
) {
    let base = parse_hex_color(&ann.color_hex);
    match ann.kind.as_str() {
        "highlight" => {
            let col = Color {
                a: if is_dark_paper {
                    ann.opacity.min(0.32)
                } else {
                    ann.opacity.min(0.40)
                },
                ..base
            };
            let targets: Vec<&NormRect> = if !ann.quad_rects.is_empty() {
                ann.quad_rects.iter().collect()
            } else {
                ann.rect.iter().collect()
            };
            for r in targets {
                frame.fill_rectangle(Point::new(r.x * w, r.y * h), Size::new(r.w * w, r.h * h), col);
            }
        }
        "underline" | "strikeout" => {
            let col = Color { a: ann.opacity.max(0.85), ..base };
            let targets: Vec<&NormRect> = if !ann.quad_rects.is_empty() {
                ann.quad_rects.iter().collect()
            } else {
                ann.rect.iter().collect()
            };
            for r in targets {
                let y = if ann.kind == "underline" {
                    (r.y + r.h) * h
                } else {
                    (r.y + r.h * 0.5) * h
                };
                frame.stroke(
                    &Path::line(Point::new(r.x * w, y), Point::new((r.x + r.w) * w, y)),
                    Stroke::default().with_color(col).with_width(ann.stroke_width.max(1.8)),
                );
            }
        }
        "ink" if ann.points.len() >= 2 => {
            let col = Color { a: ann.opacity, ..base };
            let path = Path::new(|b| {
                b.move_to(Point::new(ann.points[0][0] * w, ann.points[0][1] * h));
                for pt in &ann.points[1..] {
                    b.line_to(Point::new(pt[0] * w, pt[1] * h));
                }
            });
            frame.stroke(
                &path,
                Stroke::default()
                    .with_color(col)
                    .with_width(ann.stroke_width.max(1.5)),
            );
        }
        "rect" => {
            if let Some(r) = &ann.rect {
                let col = Color { a: ann.opacity, ..base };
                frame.stroke(
                    &Path::rectangle(Point::new(r.x * w, r.y * h), Size::new(r.w * w, r.h * h)),
                    Stroke::default().with_color(col).with_width(ann.stroke_width.max(1.5)),
                );
            }
        }
        "arrow" if ann.points.len() >= 2 => {
            let col = Color { a: ann.opacity, ..base };
            let p0 = Point::new(ann.points[0][0] * w, ann.points[0][1] * h);
            let last = ann.points[ann.points.len() - 1];
            let p1 = Point::new(last[0] * w, last[1] * h);
            let st = Stroke::default().with_color(col).with_width(ann.stroke_width.max(2.0));
            frame.stroke(&Path::line(p0, p1), st);
            let ang = (p1.y - p0.y).atan2(p1.x - p0.x);
            let head = 12.0 + ann.stroke_width;
            let h1 = Point::new(p1.x - head * (ang - 0.45).cos(), p1.y - head * (ang - 0.45).sin());
            let h2 = Point::new(p1.x - head * (ang + 0.45).cos(), p1.y - head * (ang + 0.45).sin());
            frame.stroke(&Path::line(h1, p1), st);
            frame.stroke(&Path::line(h2, p1), st);
        }
        "note" => {
            if let Some(r) = &ann.rect {
                let rx = r.x * w;
                let ry = r.y * h;
                let rw = r.w * w;
                let rh = r.h * h;
                frame.fill_rectangle(Point::new(rx, ry), Size::new(rw, rh), Color::from_rgba8(0xFD, 0xE6, 0x8A, 0.94));
                frame.stroke(
                    &Path::rectangle(Point::new(rx, ry), Size::new(rw, rh)),
                    Stroke::default()
                        .with_color(if selected {
                            Color::from_rgb8(0x38, 0xBD, 0xF8)
                        } else {
                            Color::from_rgb8(0xD9, 0x77, 0x06)
                        })
                        .with_width(if selected { 2.0 } else { 1.2 }),
                );
                frame.fill_text(CanvasText {
                    content: ann.text.clone(),
                    position: Point::new(rx + 8.0, ry + 8.0),
                    color: Color::from_rgb8(0x1E, 0x1B, 0x16),
                    size: iced::Pixels(12.0),
                    ..CanvasText::default()
                });
            }
        }
        "stamp" => {
            if let Some(r) = &ann.rect {
                let rx = r.x * w;
                let ry = r.y * h;
                let rw = r.w * w;
                let rh = r.h * h;
                frame.stroke(
                    &Path::rectangle(Point::new(rx, ry), Size::new(rw, rh)),
                    Stroke::default().with_color(base).with_width(2.0),
                );
                frame.fill_text(CanvasText {
                    content: ann.text.clone(),
                    position: Point::new(rx + 10.0, ry + rh * 0.28),
                    color: base,
                    size: iced::Pixels(12.5),
                    ..CanvasText::default()
                });
            }
        }
        _ => {}
    }
}
