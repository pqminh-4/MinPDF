use iced::mouse;
use iced::widget::canvas::{self, Frame, Geometry, Path, Stroke};
use iced::{Color, Point, Rectangle, Renderer, Theme};
use minpdf_ui::widgets::parse_hex_color;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SlideTransition {
    #[default]
    None,
    Fade,
    Slide,
    Zoom,
}

impl SlideTransition {
    pub fn label(self, vi: bool) -> &'static str {
        match (self, vi) {
            (Self::None, true) => "Tức thì",
            (Self::None, false) => "Instant",
            (Self::Fade, true) => "Mờ dần (Fade)",
            (Self::Fade, false) => "Fade",
            (Self::Slide, true) => "Trượt ngang",
            (Self::Slide, false) => "Slide",
            (Self::Zoom, true) => "Thu phóng",
            (Self::Zoom, false) => "Zoom",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::None => Self::Fade,
            Self::Fade => Self::Slide,
            Self::Slide => Self::Zoom,
            Self::Zoom => Self::None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PresentationStroke {
    pub color_hex: String,
    pub points: Vec<[f32; 2]>,
}

#[derive(Debug, Clone)]
pub enum PresentationCanvasEvent {
    LaserMoved(Option<[f32; 2]>),
    StrokeCommitted(Vec<[f32; 2]>),
    PointerActive,
}

pub struct PresentationOverlay<'a> {
    pub laser_enabled: bool,
    pub pen_enabled: bool,
    pub laser_pos: Option<[f32; 2]>,
    pub laser_trail: &'a [[f32; 2]],
    pub laser_color_hex: &'a str,
    pub pen_color_hex: &'a str,
    pub strokes: &'a [PresentationStroke],
}

#[derive(Default)]
pub struct PresentationDragState {
    drawing: bool,
    live_stroke: Vec<[f32; 2]>,
}

impl<'a> canvas::Program<PresentationCanvasEvent> for PresentationOverlay<'a> {
    type State = PresentationDragState;

    fn update(
        &self,
        state: &mut Self::State,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<PresentationCanvasEvent>> {
        let canvas::Event::Mouse(me) = event else {
            return None;
        };

        match me {
            mouse::Event::CursorLeft => {
                state.drawing = false;
                if self.laser_enabled {
                    return Some(canvas::Action::publish(
                        PresentationCanvasEvent::LaserMoved(None),
                    ));
                }
                None
            }
            mouse::Event::CursorMoved { .. } => {
                if let Some(pos) = cursor.position_in(bounds) {
                    let norm = [
                        (pos.x / bounds.width.max(1.0)).clamp(0.0, 1.0),
                        (pos.y / bounds.height.max(1.0)).clamp(0.0, 1.0),
                    ];
                    if self.pen_enabled && state.drawing {
                        state.live_stroke.push(norm);
                        return Some(canvas::Action::request_redraw().and_capture());
                    }
                    if self.laser_enabled {
                        return Some(canvas::Action::publish(
                            PresentationCanvasEvent::LaserMoved(Some(norm)),
                        ));
                    }
                    return Some(canvas::Action::publish(
                        PresentationCanvasEvent::PointerActive,
                    ));
                } else if self.laser_enabled && self.laser_pos.is_some() {
                    return Some(canvas::Action::publish(
                        PresentationCanvasEvent::LaserMoved(None),
                    ));
                }
                None
            }
            mouse::Event::ButtonPressed(mouse::Button::Left) if self.pen_enabled => {
                if let Some(pos) = cursor.position_in(bounds) {
                    let norm = [
                        (pos.x / bounds.width.max(1.0)).clamp(0.0, 1.0),
                        (pos.y / bounds.height.max(1.0)).clamp(0.0, 1.0),
                    ];
                    state.drawing = true;
                    state.live_stroke.clear();
                    state.live_stroke.push(norm);
                    return Some(canvas::Action::capture());
                }
                None
            }
            mouse::Event::ButtonReleased(mouse::Button::Left) if state.drawing => {
                state.drawing = false;
                let pts = std::mem::take(&mut state.live_stroke);
                if pts.len() >= 2 {
                    return Some(
                        canvas::Action::publish(PresentationCanvasEvent::StrokeCommitted(pts))
                            .and_capture(),
                    );
                }
                Some(canvas::Action::capture())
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

        for stroke in self.strokes {
            if stroke.points.len() >= 2 {
                let col = parse_hex_color(&stroke.color_hex);
                let p = Path::new(|b| {
                    b.move_to(Point::new(stroke.points[0][0] * w, stroke.points[0][1] * h));
                    for pt in &stroke.points[1..] {
                        b.line_to(Point::new(pt[0] * w, pt[1] * h));
                    }
                });
                frame.stroke(&p, Stroke::default().with_color(col).with_width(3.4));
            }
        }

        if state.drawing && state.live_stroke.len() >= 2 {
            let col = parse_hex_color(self.pen_color_hex);
            let p = Path::new(|b| {
                b.move_to(Point::new(
                    state.live_stroke[0][0] * w,
                    state.live_stroke[0][1] * h,
                ));
                for pt in &state.live_stroke[1..] {
                    b.line_to(Point::new(pt[0] * w, pt[1] * h));
                }
            });
            frame.stroke(&p, Stroke::default().with_color(col).with_width(3.4));
        }

        if self.laser_enabled {
            let lcol = parse_hex_color(self.laser_color_hex);
            // Fading laser tail trail
            let trail_len = self.laser_trail.len();
            if trail_len >= 2 {
                for i in 1..trail_len {
                    let frac = (i as f32) / (trail_len as f32);
                    let a = self.laser_trail[i - 1];
                    let b = self.laser_trail[i];
                    let seg = Path::line(
                        Point::new(a[0] * w, a[1] * h),
                        Point::new(b[0] * w, b[1] * h),
                    );
                    frame.stroke(
                        &seg,
                        Stroke::default()
                            .with_color(Color {
                                a: frac * 0.55,
                                ..lcol
                            })
                            .with_width(2.0 + frac * 4.5),
                    );
                }
            }
            if let Some(lp) = self.laser_pos {
                let pt = Point::new(lp[0] * w, lp[1] * h);
                frame.fill(&Path::circle(pt, 18.0), Color { a: 0.24, ..lcol });
                frame.fill(&Path::circle(pt, 7.5), Color { a: 0.92, ..lcol });
                frame.fill(&Path::circle(pt, 3.0), Color::WHITE);
            }
        }

        vec![frame.into_geometry()]
    }
}
