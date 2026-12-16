use iced::mouse;
use iced::widget::canvas::{self, Frame, Geometry, Path, Stroke};
use iced::{Color, Point, Rectangle, Renderer, Theme};

#[derive(Debug, Clone)]
pub enum PresentationCanvasEvent {
    LaserMoved(Option<[f32; 2]>),
    StrokeCommitted(Vec<[f32; 2]>),
}

pub struct PresentationOverlay<'a> {
    pub laser_enabled: bool,
    pub pen_enabled: bool,
    pub laser_pos: Option<[f32; 2]>,
    pub strokes: &'a [Vec<[f32; 2]>],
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
                        return Some(canvas::Action::publish(PresentationCanvasEvent::LaserMoved(Some(norm))));
                    }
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
                        canvas::Action::publish(PresentationCanvasEvent::StrokeCommitted(pts)).and_capture(),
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

        let pen_stroke = Stroke::default()
            .with_color(Color::from_rgb8(0x38, 0xBD, 0xF8))
            .with_width(3.2);

        for stroke in self.strokes {
            if stroke.len() >= 2 {
                let p = Path::new(|b| {
                    b.move_to(Point::new(stroke[0][0] * w, stroke[0][1] * h));
                    for pt in &stroke[1..] {
                        b.line_to(Point::new(pt[0] * w, pt[1] * h));
                    }
                });
                frame.stroke(&p, pen_stroke);
            }
        }

        if state.drawing && state.live_stroke.len() >= 2 {
            let p = Path::new(|b| {
                b.move_to(Point::new(state.live_stroke[0][0] * w, state.live_stroke[0][1] * h));
                for pt in &state.live_stroke[1..] {
                    b.line_to(Point::new(pt[0] * w, pt[1] * h));
                }
            });
            frame.stroke(&p, pen_stroke);
        }

        if self.laser_enabled {
            if let Some(lp) = self.laser_pos {
                let pt = Point::new(lp[0] * w, lp[1] * h);
                frame.fill(&Path::circle(pt, 16.0), Color::from_rgba8(0xF4, 0x3F, 0x5E, 0.24));
                frame.fill(&Path::circle(pt, 7.0), Color::from_rgba8(0xFB, 0x71, 0x85, 0.90));
                frame.fill(&Path::circle(pt, 3.0), Color::WHITE);
            }
        }

        vec![frame.into_geometry()]
    }
}
