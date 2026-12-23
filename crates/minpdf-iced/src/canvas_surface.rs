use crate::models::{
    compute_measurement_label, ActiveTool, AnnotationItem, MeasureUnit, NormRect, QueuedRedaction,
    RedactionStatus, TextEditItem,
};
use iced::mouse;
use iced::widget::canvas::{self, Frame, Geometry, LineDash, Path, Stroke, Text as CanvasText};
use iced::{Color, Font, Point, Rectangle, Renderer, Size, Theme};
use minpdf_ui::widgets::parse_hex_color;

#[derive(Debug, Clone)]
pub enum CanvasAction {
    CommitAnnotation(Box<AnnotationItem>),
    AddTextAt {
        page: usize,
        x: f32,
        y: f32,
    },
    EditOriginalTextAt {
        page: usize,
        x: f32,
        y: f32,
    },
    ClickPoint {
        page: usize,
        x: f32,
        y: f32,
    },
    MarqueeZoom {
        page: usize,
        rect: NormRect,
    },
    SelectItem(Option<u64>),
    BeginMove(u64),
    MoveItem {
        id: u64,
        dx: f32,
        dy: f32,
    },
    BeginEraseStroke,
    EraseAt {
        page: usize,
        x: f32,
        y: f32,
    },
    HandPan {
        dx: f32,
        dy: f32,
    },
    CropPage {
        page: usize,
        rect: NormRect,
    },
    QueueRedaction {
        page: usize,
        rect: NormRect,
    },
    TextDragSelected {
        page: usize,
        start: [f32; 2],
        end: [f32; 2],
    },
}

pub struct PdfOverlayCanvas<'a> {
    pub page_number: usize,
    pub page_w_pt: f64,
    pub page_h_pt: f64,
    pub measure_unit: MeasureUnit,
    pub measure_scale: f64,
    pub tool: ActiveTool,
    pub stroke_color: &'a str,
    pub active_stamp_label: &'a str,
    pub stroke_width: f32,
    pub opacity: f32,
    pub dashed: bool,
    pub is_dark_paper: bool,
    pub crop_margins: Option<[f64; 4]>,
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
    panning: bool,
    start: [f32; 2],
    current: [f32; 2],
    ink_points: Vec<[f32; 2]>,
    moving_id: Option<u64>,
    last_pos: [f32; 2],
    last_px: Point,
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
        if let canvas::Event::Window(iced::window::Event::Unfocused) = event {
            state.dragging = false;
            state.panning = false;
            state.moving_id = None;
            state.ink_points.clear();
            return None;
        }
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
                if let Some(abs_pos) = cursor.position() {
                    state.last_px = abs_pos;
                }

                match self.tool {
                    ActiveTool::Hand => {
                        state.panning = true;
                        state.dragging = true;
                        Some(canvas::Action::capture())
                    }
                    ActiveTool::Select => {
                        if let Some(hit_id) = self.hit_test(norm) {
                            state.moving_id = Some(hit_id);
                            state.dragging = true;
                            Some(
                                canvas::Action::publish(CanvasAction::BeginMove(hit_id))
                                    .and_capture(),
                            )
                        } else {
                            state.moving_id = None;
                            state.dragging = true;
                            Some(
                                canvas::Action::publish(CanvasAction::SelectItem(None))
                                    .and_capture(),
                            )
                        }
                    }
                    ActiveTool::AddText => Some(
                        canvas::Action::publish(CanvasAction::AddTextAt {
                            page: self.page_number,
                            x: norm[0],
                            y: norm[1],
                        })
                        .and_capture(),
                    ),
                    ActiveTool::EditOriginalText => Some(
                        canvas::Action::publish(CanvasAction::EditOriginalTextAt {
                            page: self.page_number,
                            x: norm[0],
                            y: norm[1],
                        })
                        .and_capture(),
                    ),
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
                            native_obj_num: None,
                            author: String::new(),
                            replies: vec![],
                            image_bytes: None,
                        };
                        Some(
                            canvas::Action::publish(CanvasAction::CommitAnnotation(Box::new(ann)))
                                .and_capture(),
                        )
                    }
                    ActiveTool::Stamp => {
                        let label = if self.active_stamp_label.trim().is_empty() {
                            "ĐÃ DUYỆT / APPROVED"
                        } else {
                            self.active_stamp_label.trim()
                        };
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
                            text: label.to_string(),
                            native_obj_num: None,
                            author: String::new(),
                            replies: vec![],
                            image_bytes: None,
                        };
                        Some(
                            canvas::Action::publish(CanvasAction::CommitAnnotation(Box::new(ann)))
                                .and_capture(),
                        )
                    }
                    ActiveTool::Eraser => {
                        state.dragging = true;
                        Some(canvas::Action::publish(CanvasAction::BeginEraseStroke).and_capture())
                    }
                    ActiveTool::Ink
                    | ActiveTool::Polygon
                    | ActiveTool::MeasurePerimeter
                    | ActiveTool::MeasureArea => {
                        state.ink_points.clear();
                        state.ink_points.push(norm);
                        state.dragging = true;
                        Some(canvas::Action::capture())
                    }
                    ActiveTool::MarqueeZoom
                    | ActiveTool::Highlight
                    | ActiveTool::Underline
                    | ActiveTool::Strikeout
                    | ActiveTool::Squiggly
                    | ActiveTool::Rect
                    | ActiveTool::Ellipse
                    | ActiveTool::Line
                    | ActiveTool::Arrow
                    | ActiveTool::Callout
                    | ActiveTool::MeasureDistance
                    | ActiveTool::Crop
                    | ActiveTool::Redact => {
                        state.dragging = true;
                        Some(canvas::Action::capture())
                    }
                }
            }
            mouse::Event::CursorMoved { position } if state.dragging => {
                if state.panning {
                    let dx = position.x - state.last_px.x;
                    let dy = position.y - state.last_px.y;
                    state.last_px = *position;
                    if dx.abs() + dy.abs() > 0.5 {
                        return Some(
                            canvas::Action::publish(CanvasAction::HandPan { dx, dy }).and_capture(),
                        );
                    }
                    return Some(canvas::Action::capture());
                }
                let norm = to_norm(*position);
                state.current = norm;
                if let Some(id) = state.moving_id {
                    let dx = norm[0] - state.last_pos[0];
                    let dy = norm[1] - state.last_pos[1];
                    state.last_pos = norm;
                    return Some(
                        canvas::Action::publish(CanvasAction::MoveItem { id, dx, dy })
                            .and_capture(),
                    );
                }
                if matches!(
                    self.tool,
                    ActiveTool::Ink
                        | ActiveTool::Polygon
                        | ActiveTool::MeasurePerimeter
                        | ActiveTool::MeasureArea
                ) {
                    let min_step = if self.tool == ActiveTool::Ink {
                        0.003
                    } else {
                        0.015
                    };
                    let push = state
                        .ink_points
                        .last()
                        .map(|p| (p[0] - norm[0]).abs() + (p[1] - norm[1]).abs() > min_step)
                        .unwrap_or(true);
                    if push {
                        state.ink_points.push(norm);
                    }
                    return Some(canvas::Action::request_redraw().and_capture());
                }
                if self.tool == ActiveTool::Eraser {
                    return Some(
                        canvas::Action::publish(CanvasAction::EraseAt {
                            page: self.page_number,
                            x: norm[0],
                            y: norm[1],
                        })
                        .and_capture(),
                    );
                }
                Some(canvas::Action::request_redraw().and_capture())
            }
            mouse::Event::ButtonReleased(mouse::Button::Left) if state.dragging => {
                state.dragging = false;
                if state.panning {
                    state.panning = false;
                    return Some(canvas::Action::capture());
                }
                if state.moving_id.take().is_some() {
                    return Some(canvas::Action::capture());
                }
                if self.tool == ActiveTool::Eraser {
                    return Some(
                        canvas::Action::publish(CanvasAction::EraseAt {
                            page: self.page_number,
                            x: state.current[0],
                            y: state.current[1],
                        })
                        .and_capture(),
                    );
                }
                let x = state.start[0].min(state.current[0]);
                let y = state.start[1].min(state.current[1]);
                let w = (state.current[0] - state.start[0]).abs();
                let h = (state.current[1] - state.start[1]).abs();

                match self.tool {
                    ActiveTool::Select => {
                        if w + h > 0.012 {
                            Some(
                                canvas::Action::publish(CanvasAction::TextDragSelected {
                                    page: self.page_number,
                                    start: state.start,
                                    end: state.current,
                                })
                                .and_capture(),
                            )
                        } else {
                            Some(
                                canvas::Action::publish(CanvasAction::ClickPoint {
                                    page: self.page_number,
                                    x: state.start[0],
                                    y: state.start[1],
                                })
                                .and_capture(),
                            )
                        }
                    }
                    ActiveTool::MarqueeZoom => {
                        if w > 0.03 && h > 0.03 {
                            Some(
                                canvas::Action::publish(CanvasAction::MarqueeZoom {
                                    page: self.page_number,
                                    rect: NormRect { x, y, w, h },
                                })
                                .and_capture(),
                            )
                        } else {
                            Some(canvas::Action::capture())
                        }
                    }
                    ActiveTool::Highlight
                    | ActiveTool::Underline
                    | ActiveTool::Strikeout
                    | ActiveTool::Squiggly => {
                        if w > 0.01 && h > 0.006 {
                            let kind = match self.tool {
                                ActiveTool::Underline => "underline",
                                ActiveTool::Strikeout => "strikeout",
                                ActiveTool::Squiggly => "squiggly",
                                _ => "highlight",
                            };
                            let ann = AnnotationItem {
                                id: 0,
                                page_number: self.page_number,
                                kind: kind.to_string(),
                                color_hex: self.stroke_color.to_string(),
                                opacity: if kind == "highlight" {
                                    self.opacity.min(0.45)
                                } else {
                                    0.9
                                },
                                stroke_width: self.stroke_width,
                                dashed: false,
                                rect: None,
                                quad_rects: vec![NormRect { x, y, w, h }],
                                points: vec![],
                                text: String::new(),
                                native_obj_num: None,
                                author: String::new(),
                                replies: vec![],
                                image_bytes: None,
                            };
                            Some(
                                canvas::Action::publish(CanvasAction::CommitAnnotation(Box::new(
                                    ann,
                                )))
                                .and_capture(),
                            )
                        } else {
                            Some(canvas::Action::capture())
                        }
                    }
                    ActiveTool::Ink
                    | ActiveTool::Polygon
                    | ActiveTool::MeasurePerimeter
                    | ActiveTool::MeasureArea => {
                        let pts = std::mem::take(&mut state.ink_points);
                        if pts.len() >= 2 {
                            let kind = match self.tool {
                                ActiveTool::Polygon => "polygon",
                                ActiveTool::MeasurePerimeter => "measure_perimeter",
                                ActiveTool::MeasureArea => "measure_area",
                                _ => "ink",
                            };
                            let label = if self.tool.is_measurement() {
                                compute_measurement_label(
                                    kind,
                                    &pts,
                                    self.page_w_pt,
                                    self.page_h_pt,
                                    self.measure_unit,
                                    self.measure_scale,
                                )
                            } else {
                                String::new()
                            };
                            let ann = AnnotationItem {
                                id: 0,
                                page_number: self.page_number,
                                kind: kind.to_string(),
                                color_hex: self.stroke_color.to_string(),
                                opacity: self.opacity,
                                stroke_width: self.stroke_width,
                                dashed: self.dashed,
                                rect: None,
                                quad_rects: vec![],
                                points: pts,
                                text: label,
                                native_obj_num: None,
                                author: String::new(),
                                replies: vec![],
                                image_bytes: None,
                            };
                            Some(
                                canvas::Action::publish(CanvasAction::CommitAnnotation(Box::new(
                                    ann,
                                )))
                                .and_capture(),
                            )
                        } else {
                            Some(canvas::Action::capture())
                        }
                    }
                    ActiveTool::Rect | ActiveTool::Ellipse | ActiveTool::Callout => {
                        if w > 0.012 && h > 0.012 {
                            let kind = match self.tool {
                                ActiveTool::Ellipse => "ellipse",
                                ActiveTool::Callout => "callout",
                                _ => "rect",
                            };
                            let ann = AnnotationItem {
                                id: 0,
                                page_number: self.page_number,
                                kind: kind.to_string(),
                                color_hex: self.stroke_color.to_string(),
                                opacity: self.opacity,
                                stroke_width: self.stroke_width,
                                dashed: self.dashed,
                                rect: Some(NormRect { x, y, w, h }),
                                quad_rects: vec![],
                                points: if kind == "callout" {
                                    vec![[(x - 0.06).max(0.01), (y + h * 0.5).clamp(0.02, 0.98)]]
                                } else {
                                    vec![]
                                },
                                text: if kind == "callout" {
                                    "Chú thích...".to_string()
                                } else {
                                    String::new()
                                },
                                native_obj_num: None,
                                author: String::new(),
                                replies: vec![],
                                image_bytes: None,
                            };
                            Some(
                                canvas::Action::publish(CanvasAction::CommitAnnotation(Box::new(
                                    ann,
                                )))
                                .and_capture(),
                            )
                        } else {
                            Some(canvas::Action::capture())
                        }
                    }
                    ActiveTool::Arrow | ActiveTool::Line | ActiveTool::MeasureDistance => {
                        if w + h > 0.014 {
                            let kind = match self.tool {
                                ActiveTool::Line => "line",
                                ActiveTool::MeasureDistance => "measure_distance",
                                _ => "arrow",
                            };
                            let pts = vec![state.start, state.current];
                            let label = if kind == "measure_distance" {
                                compute_measurement_label(
                                    kind,
                                    &pts,
                                    self.page_w_pt,
                                    self.page_h_pt,
                                    self.measure_unit,
                                    self.measure_scale,
                                )
                            } else {
                                String::new()
                            };
                            let ann = AnnotationItem {
                                id: 0,
                                page_number: self.page_number,
                                kind: kind.to_string(),
                                color_hex: self.stroke_color.to_string(),
                                opacity: self.opacity,
                                stroke_width: self.stroke_width,
                                dashed: self.dashed,
                                rect: None,
                                quad_rects: vec![],
                                points: pts,
                                text: label,
                                native_obj_num: None,
                                author: String::new(),
                                replies: vec![],
                                image_bytes: None,
                            };
                            Some(
                                canvas::Action::publish(CanvasAction::CommitAnnotation(Box::new(
                                    ann,
                                )))
                                .and_capture(),
                            )
                        } else {
                            Some(canvas::Action::capture())
                        }
                    }
                    ActiveTool::Crop => {
                        if w > 0.15 && h > 0.15 {
                            Some(
                                canvas::Action::publish(CanvasAction::CropPage {
                                    page: self.page_number,
                                    rect: NormRect { x, y, w, h },
                                })
                                .and_capture(),
                            )
                        } else {
                            Some(canvas::Action::capture())
                        }
                    }
                    ActiveTool::Redact => {
                        if w > 0.01 && h > 0.008 {
                            Some(
                                canvas::Action::publish(CanvasAction::QueueRedaction {
                                    page: self.page_number,
                                    rect: NormRect { x, y, w, h },
                                })
                                .and_capture(),
                            )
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
            draw_annotation(
                &mut frame,
                w,
                h,
                ann,
                self.is_dark_paper,
                self.selected_id == Some(ann.id),
            );
        }

        // 3. Committed Vietnamese text edits
        for txt in self.text_edits {
            if txt.page_number != self.page_number {
                continue;
            }
            let c = parse_hex_color(&txt.color_hex);
            let col = Color {
                a: txt.opacity,
                ..c
            };
            let rx = txt.rect.x * w;
            let ry = txt.rect.y * h;
            let rw = txt.rect.w * w;
            let rh = txt.rect.h * h;
            let selected = self.selected_id == Some(txt.id);
            if let Some(ref bg) = txt.bg_color_hex {
                if !bg.trim().is_empty() {
                    let bgc = parse_hex_color(bg);
                    frame.fill_rectangle(Point::new(rx, ry), Size::new(rw, rh), bgc);
                }
            }
            if let Some(ref bd) = txt.border_color_hex {
                if !bd.trim().is_empty() && txt.border_width > 0.1 {
                    let bdc = parse_hex_color(bd);
                    frame.stroke(
                        &Path::rectangle(Point::new(rx, ry), Size::new(rw, rh)),
                        Stroke::default()
                            .with_color(bdc)
                            .with_width(txt.border_width.max(1.0)),
                    );
                }
            }
            if selected {
                frame.fill_rectangle(
                    Point::new(rx - 4.0, ry - 4.0),
                    Size::new(rw + 8.0, rh + 8.0),
                    Color::from_rgba(0.22, 0.74, 0.97, 0.14),
                );
                frame.stroke(
                    &Path::rectangle(
                        Point::new(rx - 4.0, ry - 4.0),
                        Size::new(rw + 8.0, rh + 8.0),
                    ),
                    Stroke::default()
                        .with_color(Color::from_rgb8(0x38, 0xBD, 0xF8))
                        .with_width(1.4),
                );
            }
            let scale = (w / 595.28).max(0.4);
            let font = if txt.mono {
                Font {
                    weight: if txt.bold {
                        iced::font::Weight::Bold
                    } else {
                        iced::font::Weight::Normal
                    },
                    ..Font::MONOSPACE
                }
            } else if txt.bold {
                minpdf_ui::minstudio_ui::fonts::DISPLAY_BOLD
            } else {
                minpdf_ui::minstudio_ui::fonts::UI_REGULAR
            };
            frame.fill_text(CanvasText {
                content: txt.text.clone(),
                position: Point::new(rx + 4.0, ry + 4.0),
                color: col,
                size: iced::Pixels(txt.font_size * scale),
                font,
                ..CanvasText::default()
            });
        }

        // 3a. Active pending Crop margin dim preview
        if let Some([ml, mt, mr, mb]) = self.crop_margins {
            let cx = (ml as f32).clamp(0.0, 0.9) * w;
            let cy = (mt as f32).clamp(0.0, 0.9) * h;
            let cw = (1.0 - (ml + mr) as f32).clamp(0.05, 1.0) * w;
            let ch = (1.0 - (mt + mb) as f32).clamp(0.05, 1.0) * h;
            let dim = Color::from_rgba8(0x04, 0x07, 0x11, 0.45);
            if cy > 0.5 {
                frame.fill_rectangle(Point::new(0.0, 0.0), Size::new(w, cy), dim);
            }
            if cy + ch < h - 0.5 {
                frame.fill_rectangle(Point::new(0.0, cy + ch), Size::new(w, h - (cy + ch)), dim);
            }
            if cx > 0.5 {
                frame.fill_rectangle(Point::new(0.0, cy), Size::new(cx, ch), dim);
            }
            if cx + cw < w - 0.5 {
                frame.fill_rectangle(Point::new(cx + cw, cy), Size::new(w - (cx + cw), ch), dim);
            }
            frame.stroke(
                &Path::rectangle(Point::new(cx, cy), Size::new(cw, ch)),
                make_stroke(Color::from_rgb8(0x38, 0xBD, 0xF8), 1.6, true),
            );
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
                        b.move_to(Point::new(
                            state.ink_points[0][0] * w,
                            state.ink_points[0][1] * h,
                        ));
                        for pt in &state.ink_points[1..] {
                            b.line_to(Point::new(pt[0] * w, pt[1] * h));
                        }
                    });
                    frame.stroke(&path, make_stroke(col, self.stroke_width, self.dashed));
                }
                ActiveTool::Underline | ActiveTool::Strikeout => {
                    let line_y = if self.tool == ActiveTool::Underline {
                        y + rh
                    } else {
                        y + rh * 0.5
                    };
                    frame.stroke(
                        &Path::line(Point::new(x, line_y), Point::new(x + rw, line_y)),
                        make_stroke(col, self.stroke_width.max(2.0), false),
                    );
                }
                ActiveTool::Rect | ActiveTool::Highlight | ActiveTool::Crop => {
                    frame.fill_rectangle(
                        Point::new(x, y),
                        Size::new(rw, rh),
                        Color { a: 0.24, ..col },
                    );
                    frame.stroke(
                        &Path::rectangle(Point::new(x, y), Size::new(rw, rh)),
                        make_stroke(col, 1.6, self.tool == ActiveTool::Rect && self.dashed),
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
                    frame.stroke(
                        &Path::line(p0, p1),
                        make_stroke(col, self.stroke_width, self.dashed),
                    );
                }
                _ => {}
            }
        }

        vec![frame.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        state: &Self::State,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if !cursor.is_over(bounds) {
            return mouse::Interaction::default();
        }
        match self.tool {
            ActiveTool::Hand => {
                if state.panning {
                    mouse::Interaction::Grabbing
                } else {
                    mouse::Interaction::Grab
                }
            }
            ActiveTool::Select => mouse::Interaction::Text,
            ActiveTool::AddText => mouse::Interaction::Text,
            _ => mouse::Interaction::Crosshair,
        }
    }
}

pub fn point_to_segment_dist(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let abx = b[0] - a[0];
    let aby = b[1] - a[1];
    let len2 = abx * abx + aby * aby;
    if len2 <= 1e-8 {
        return ((p[0] - a[0]).powi(2) + (p[1] - a[1]).powi(2)).sqrt();
    }
    let t = (((p[0] - a[0]) * abx + (p[1] - a[1]) * aby) / len2).clamp(0.0, 1.0);
    let proj_x = a[0] + t * abx;
    let proj_y = a[1] + t * aby;
    ((p[0] - proj_x).powi(2) + (p[1] - proj_y).powi(2)).sqrt()
}

pub fn polyline_hit(points: &[[f32; 2]], p: [f32; 2], tol: f32) -> bool {
    if points.len() == 1 {
        return ((p[0] - points[0][0]).powi(2) + (p[1] - points[0][1]).powi(2)).sqrt() <= tol;
    }
    points
        .windows(2)
        .any(|seg| point_to_segment_dist(p, seg[0], seg[1]) <= tol)
}

fn make_stroke(color: Color, width: f32, dashed: bool) -> Stroke<'static> {
    let mut st = Stroke::default().with_color(color).with_width(width);
    if dashed {
        st.line_dash = LineDash {
            segments: &[6.0, 4.0],
            offset: 0,
        };
    }
    st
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
            if !ann.points.is_empty() && polyline_hit(&ann.points, p, 0.018) {
                return Some(ann.id);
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
    let scale = (w / 595.28).max(0.45);
    let sel_stroke = Stroke::default()
        .with_color(Color::from_rgb8(0x38, 0xBD, 0xF8))
        .with_width(1.6);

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
                frame.fill_rectangle(
                    Point::new(r.x * w, r.y * h),
                    Size::new(r.w * w, r.h * h),
                    col,
                );
                if selected {
                    frame.stroke(
                        &Path::rectangle(Point::new(r.x * w, r.y * h), Size::new(r.w * w, r.h * h)),
                        sel_stroke,
                    );
                }
            }
        }
        "underline" | "strikeout" => {
            let col = Color {
                a: ann.opacity.max(0.85),
                ..base
            };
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
                    make_stroke(col, ann.stroke_width.max(1.8), ann.dashed),
                );
                if selected {
                    frame.stroke(
                        &Path::rectangle(Point::new(r.x * w, r.y * h), Size::new(r.w * w, r.h * h)),
                        sel_stroke,
                    );
                }
            }
        }
        "ink" if ann.points.len() >= 2 => {
            let col = Color {
                a: ann.opacity,
                ..base
            };
            let path = Path::new(|b| {
                b.move_to(Point::new(ann.points[0][0] * w, ann.points[0][1] * h));
                for pt in &ann.points[1..] {
                    b.line_to(Point::new(pt[0] * w, pt[1] * h));
                }
            });
            frame.stroke(
                &path,
                make_stroke(col, ann.stroke_width.max(1.5), ann.dashed),
            );
            if selected {
                frame.stroke(
                    &path,
                    make_stroke(Color::from_rgb8(0x38, 0xBD, 0xF8), 1.0, true),
                );
            }
        }
        "rect" => {
            if let Some(r) = &ann.rect {
                let col = Color {
                    a: ann.opacity,
                    ..base
                };
                frame.stroke(
                    &Path::rectangle(Point::new(r.x * w, r.y * h), Size::new(r.w * w, r.h * h)),
                    make_stroke(
                        if selected {
                            Color::from_rgb8(0x38, 0xBD, 0xF8)
                        } else {
                            col
                        },
                        ann.stroke_width.max(1.5),
                        ann.dashed,
                    ),
                );
            }
        }
        "arrow" if ann.points.len() >= 2 => {
            let col = Color {
                a: ann.opacity,
                ..base
            };
            let p0 = Point::new(ann.points[0][0] * w, ann.points[0][1] * h);
            let last = ann.points[ann.points.len() - 1];
            let p1 = Point::new(last[0] * w, last[1] * h);
            let draw_col = if selected {
                Color::from_rgb8(0x38, 0xBD, 0xF8)
            } else {
                col
            };
            let shaft_st = make_stroke(draw_col, ann.stroke_width.max(2.0), ann.dashed);
            let head_st = make_stroke(draw_col, ann.stroke_width.max(2.0), false);
            frame.stroke(&Path::line(p0, p1), shaft_st);
            let ang = (p1.y - p0.y).atan2(p1.x - p0.x);
            let head = (12.0 + ann.stroke_width) * scale.clamp(0.7, 1.5);
            let h1 = Point::new(
                p1.x - head * (ang - 0.45).cos(),
                p1.y - head * (ang - 0.45).sin(),
            );
            let h2 = Point::new(
                p1.x - head * (ang + 0.45).cos(),
                p1.y - head * (ang + 0.45).sin(),
            );
            frame.stroke(&Path::line(h1, p1), head_st);
            frame.stroke(&Path::line(h2, p1), head_st);
        }
        "note" => {
            if let Some(r) = &ann.rect {
                let rx = r.x * w;
                let ry = r.y * h;
                let rw = r.w * w;
                let rh = r.h * h;
                let bg = parse_hex_color(&ann.color_hex);
                frame.fill_rectangle(
                    Point::new(rx, ry),
                    Size::new(rw, rh),
                    Color {
                        a: ann.opacity.clamp(0.6, 0.98),
                        ..bg
                    },
                );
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
                    position: Point::new(rx + 6.0 * scale, ry + 6.0 * scale),
                    color: Color::from_rgb8(0x1E, 0x1B, 0x16),
                    size: iced::Pixels((11.5 * scale).clamp(8.0, 26.0)),
                    font: minpdf_ui::minstudio_ui::fonts::UI_REGULAR,
                    ..CanvasText::default()
                });
            }
        }
        "squiggly" => {
            let col = Color {
                a: ann.opacity.max(0.85),
                ..base
            };
            let targets: Vec<&NormRect> = if !ann.quad_rects.is_empty() {
                ann.quad_rects.iter().collect()
            } else {
                ann.rect.iter().collect()
            };
            for r in targets {
                let y = (r.y + r.h) * h;
                let x1 = r.x * w;
                let x2 = (r.x + r.w) * w;
                let path = Path::new(|b| {
                    b.move_to(Point::new(x1, y));
                    let mut cx = x1;
                    let mut up = true;
                    while cx + 4.0 <= x2 {
                        cx += 4.0;
                        b.line_to(Point::new(cx, if up { y - 2.2 } else { y + 2.2 }));
                        up = !up;
                    }
                });
                frame.stroke(&path, make_stroke(col, ann.stroke_width.max(1.4), false));
            }
        }
        "ellipse" => {
            if let Some(r) = &ann.rect {
                let cx = (r.x + r.w * 0.5) * w;
                let cy = (r.y + r.h * 0.5) * h;
                let rx = (r.w * w * 0.5).max(2.0);
                let ry = (r.h * h * 0.5).max(2.0);
                let path = Path::new(|b| {
                    for i in 0..=48 {
                        let a = (i as f32 / 48.0) * std::f32::consts::TAU;
                        let pt = Point::new(cx + rx * a.cos(), cy + ry * a.sin());
                        if i == 0 {
                            b.move_to(pt);
                        } else {
                            b.line_to(pt);
                        }
                    }
                });
                let col = Color {
                    a: ann.opacity,
                    ..base
                };
                frame.stroke(
                    &path,
                    make_stroke(
                        if selected {
                            Color::from_rgb8(0x38, 0xBD, 0xF8)
                        } else {
                            col
                        },
                        ann.stroke_width.max(1.5),
                        ann.dashed,
                    ),
                );
            }
        }
        "line" | "measure_distance" if ann.points.len() >= 2 => {
            let p0 = Point::new(ann.points[0][0] * w, ann.points[0][1] * h);
            let last = ann.points[ann.points.len() - 1];
            let p1 = Point::new(last[0] * w, last[1] * h);
            let col = Color {
                a: ann.opacity,
                ..base
            };
            let draw_col = if selected {
                Color::from_rgb8(0x38, 0xBD, 0xF8)
            } else {
                col
            };
            frame.stroke(
                &Path::line(p0, p1),
                make_stroke(draw_col, ann.stroke_width.max(1.8), ann.dashed),
            );
            if ann.kind == "measure_distance" && !ann.text.is_empty() {
                let mx = (p0.x + p1.x) * 0.5;
                let my = (p0.y + p1.y) * 0.5 - 12.0;
                frame.fill_rectangle(
                    Point::new(mx - 34.0, my - 2.0),
                    Size::new(68.0, 16.0),
                    Color::from_rgba8(15, 23, 42, 0.88),
                );
                frame.fill_text(CanvasText {
                    content: ann.text.clone(),
                    position: Point::new(mx - 30.0, my),
                    color: Color::WHITE,
                    size: iced::Pixels(10.5),
                    font: minpdf_ui::minstudio_ui::fonts::MONO_MEDIUM,
                    ..CanvasText::default()
                });
            }
        }
        "polygon" | "measure_perimeter" | "measure_area" if ann.points.len() >= 2 => {
            let col = Color {
                a: ann.opacity,
                ..base
            };
            let draw_col = if selected {
                Color::from_rgb8(0x38, 0xBD, 0xF8)
            } else {
                col
            };
            let path = Path::new(|b| {
                b.move_to(Point::new(ann.points[0][0] * w, ann.points[0][1] * h));
                for pt in &ann.points[1..] {
                    b.line_to(Point::new(pt[0] * w, pt[1] * h));
                }
                if ann.kind == "polygon" || ann.kind == "measure_area" {
                    b.close();
                }
            });
            if ann.kind == "measure_area" {
                frame.fill(
                    &path,
                    Color {
                        a: 0.16,
                        ..draw_col
                    },
                );
            }
            frame.stroke(
                &path,
                make_stroke(draw_col, ann.stroke_width.max(1.8), ann.dashed),
            );
            if !ann.text.is_empty() {
                let cx = ann.points.iter().map(|p| p[0] * w).sum::<f32>() / ann.points.len() as f32;
                let cy = ann.points.iter().map(|p| p[1] * h).sum::<f32>() / ann.points.len() as f32;
                frame.fill_rectangle(
                    Point::new(cx - 42.0, cy - 8.0),
                    Size::new(84.0, 17.0),
                    Color::from_rgba8(15, 23, 42, 0.88),
                );
                frame.fill_text(CanvasText {
                    content: ann.text.clone(),
                    position: Point::new(cx - 38.0, cy - 6.0),
                    color: Color::WHITE,
                    size: iced::Pixels(10.2),
                    font: minpdf_ui::minstudio_ui::fonts::MONO_MEDIUM,
                    ..CanvasText::default()
                });
            }
        }
        "callout" => {
            if let Some(r) = &ann.rect {
                let rx = r.x * w;
                let ry = r.y * h;
                let rw = r.w * w;
                let rh = r.h * h;
                if let Some(anchor) = ann.points.first() {
                    frame.stroke(
                        &Path::line(
                            Point::new(anchor[0] * w, anchor[1] * h),
                            Point::new(rx, ry + rh * 0.5),
                        ),
                        make_stroke(base, 1.8, false),
                    );
                }
                frame.fill_rectangle(
                    Point::new(rx, ry),
                    Size::new(rw, rh),
                    Color::from_rgba8(255, 255, 255, 0.94),
                );
                frame.stroke(
                    &Path::rectangle(Point::new(rx, ry), Size::new(rw, rh)),
                    Stroke::default()
                        .with_color(if selected {
                            Color::from_rgb8(0x38, 0xBD, 0xF8)
                        } else {
                            base
                        })
                        .with_width(1.6),
                );
                frame.fill_text(CanvasText {
                    content: ann.text.clone(),
                    position: Point::new(rx + 6.0, ry + 5.0),
                    color: Color::from_rgb8(15, 23, 42),
                    size: iced::Pixels((11.0 * scale).clamp(8.5, 22.0)),
                    font: minpdf_ui::minstudio_ui::fonts::UI_MEDIUM,
                    ..CanvasText::default()
                });
            }
        }
        "image_stamp" => {
            if let Some(r) = &ann.rect {
                let rx = r.x * w;
                let ry = r.y * h;
                let rw = r.w * w;
                let rh = r.h * h;
                frame.fill_rectangle(
                    Point::new(rx, ry),
                    Size::new(rw, rh),
                    Color::from_rgba8(56, 189, 248, 0.14),
                );
                frame.stroke(
                    &Path::rectangle(Point::new(rx, ry), Size::new(rw, rh)),
                    make_stroke(
                        if selected {
                            Color::from_rgb8(0x38, 0xBD, 0xF8)
                        } else {
                            base
                        },
                        1.8,
                        true,
                    ),
                );
                frame.fill_text(CanvasText {
                    content: if ann.text.is_empty() {
                        "[IMAGE / SIGNATURE]".to_string()
                    } else {
                        ann.text.clone()
                    },
                    position: Point::new(rx + 6.0, ry + rh * 0.35),
                    color: base,
                    size: iced::Pixels((11.0 * scale).clamp(8.5, 22.0)),
                    font: minpdf_ui::minstudio_ui::fonts::UI_SEMIBOLD,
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
                    Stroke::default()
                        .with_color(if selected {
                            Color::from_rgb8(0x38, 0xBD, 0xF8)
                        } else {
                            base
                        })
                        .with_width(2.0),
                );
                frame.fill_text(CanvasText {
                    content: ann.text.clone(),
                    position: Point::new(rx + 8.0 * scale, ry + rh * 0.25),
                    color: base,
                    size: iced::Pixels((12.0 * scale).clamp(8.0, 28.0)),
                    font: minpdf_ui::minstudio_ui::fonts::DISPLAY_BOLD,
                    ..CanvasText::default()
                });
            }
        }
        _ => {}
    }
}

/// Interactive hand-drawing pad for Visual e-Signature Vault.
pub struct SignaturePadCanvas<'a> {
    pub strokes: &'a [Vec<[f32; 2]>],
    pub ink_color_hex: &'a str,
}

#[derive(Default)]
pub struct SignaturePadState {
    drawing: bool,
    live: Vec<[f32; 2]>,
}

impl<'a> canvas::Program<Vec<[f32; 2]>> for SignaturePadCanvas<'a> {
    type State = SignaturePadState;

    fn update(
        &self,
        state: &mut Self::State,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Vec<[f32; 2]>>> {
        let canvas::Event::Mouse(me) = event else {
            return None;
        };
        match me {
            mouse::Event::ButtonPressed(mouse::Button::Left) => {
                let pos = cursor.position_in(bounds)?;
                let norm = [
                    (pos.x / bounds.width.max(1.0)).clamp(0.0, 1.0),
                    (pos.y / bounds.height.max(1.0)).clamp(0.0, 1.0),
                ];
                state.drawing = true;
                state.live.clear();
                state.live.push(norm);
                Some(canvas::Action::request_redraw().and_capture())
            }
            mouse::Event::CursorMoved { .. } if state.drawing => {
                if let Some(pos) = cursor.position_in(bounds) {
                    let norm = [
                        (pos.x / bounds.width.max(1.0)).clamp(0.0, 1.0),
                        (pos.y / bounds.height.max(1.0)).clamp(0.0, 1.0),
                    ];
                    state.live.push(norm);
                    return Some(canvas::Action::request_redraw().and_capture());
                }
                None
            }
            mouse::Event::ButtonReleased(mouse::Button::Left) if state.drawing => {
                state.drawing = false;
                let pts = std::mem::take(&mut state.live);
                if pts.len() >= 2 {
                    Some(canvas::Action::publish(pts).and_capture())
                } else {
                    Some(canvas::Action::capture())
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
        frame.fill_rectangle(
            Point::ORIGIN,
            bounds.size(),
            Color::from_rgb8(0xFF, 0xFF, 0xFF),
        );
        // Subtle signature baseline
        frame.stroke(
            &Path::line(Point::new(16.0, h * 0.78), Point::new(w - 16.0, h * 0.78)),
            make_stroke(Color::from_rgba8(148, 163, 184, 0.55), 1.0, true),
        );
        let col = parse_hex_color(self.ink_color_hex);
        let st = Stroke::default().with_color(col).with_width(2.6);
        for stroke in self.strokes {
            if stroke.len() >= 2 {
                let p = Path::new(|b| {
                    b.move_to(Point::new(stroke[0][0] * w, stroke[0][1] * h));
                    for pt in &stroke[1..] {
                        b.line_to(Point::new(pt[0] * w, pt[1] * h));
                    }
                });
                frame.stroke(&p, st);
            }
        }
        if state.drawing && state.live.len() >= 2 {
            let p = Path::new(|b| {
                b.move_to(Point::new(state.live[0][0] * w, state.live[0][1] * h));
                for pt in &state.live[1..] {
                    b.line_to(Point::new(pt[0] * w, pt[1] * h));
                }
            });
            frame.stroke(&p, st);
        }
        vec![frame.into_geometry()]
    }
}
