use backend::ffmpeg::format_time;
use egui::{pos2, vec2, Align2, Color32, CursorIcon, FontId, Rect, Sense, Shape, Stroke, Ui};

use crate::render_ranges::{HideChoice, RangeInput};

const RULER_HEIGHT: f32 = 20.0;
const BAR_HEIGHT: f32 = 30.0;
const HANDLE_WIDTH: f32 = 10.0;
const MIN_RANGE_SECS: f32 = 0.2;

#[derive(Default)]
pub struct TimelineOutput {
    /// A start or stop was dragged.
    pub ranges_changed: bool,
    /// Time in the video that was clicked or dragged on, to move the preview to.
    pub seek_to_secs: Option<f32>,
}

fn range_color(choice: HideChoice, dark: bool) -> Color32 {
    match (choice, dark) {
        (HideChoice::SameAsOsdOptions, true) => Color32::from_rgb(70, 110, 150),
        (HideChoice::SameAsOsdOptions, false) => Color32::from_rgb(120, 165, 205),
        (HideChoice::Nothing, true) => Color32::from_rgb(47, 125, 79),
        (HideChoice::Nothing, false) => Color32::from_rgb(110, 190, 140),
        (HideChoice::Faa, true) => Color32::from_rgb(138, 47, 106),
        (HideChoice::Faa, false) => Color32::from_rgb(200, 110, 170),
        (HideChoice::Custom, true) => Color32::from_rgb(168, 120, 42),
        (HideChoice::Custom, false) => Color32::from_rgb(220, 175, 90),
        (HideChoice::NoOsd, true) => Color32::from_rgb(105, 105, 115),
        (HideChoice::NoOsd, false) => Color32::from_rgb(160, 160, 170),
    }
}

/// What the colors of the ranges mean.
pub fn legend(ui: &mut Ui) {
    let dark = ui.visuals().dark_mode;
    ui.horizontal_wrapped(|ui| {
        ui.label("Ranges:");
        for (choice, text) in [
            (HideChoice::SameAsOsdOptions, "as OSD options"),
            (HideChoice::Nothing, "nothing hidden"),
            (HideChoice::Faa, "FAA mode"),
            (HideChoice::Custom, "custom"),
            (HideChoice::NoOsd, "no OSD"),
        ] {
            ui.colored_label(range_color(choice, dark), "■");
            ui.label(text);
            ui.add_space(6.0);
        }
        ui.weak("Outside the ranges the options for the whole video apply.");
    });
}

/// The whole video as a bar with the ranges on it and the previewed frame as a marker.
/// Click or drag on the bar to move the preview, drag the edges of a range to change it.
pub fn timeline(
    ui: &mut Ui,
    ranges: &mut [RangeInput],
    duration_secs: f32,
    playhead_secs: Option<f32>,
    outside_ranges_rendered: bool,
) -> TimelineOutput {
    let mut output = TimelineOutput::default();
    let dark = ui.visuals().dark_mode;
    let duration = duration_secs.max(0.001);

    let width = ui.available_width().max(200.0);
    let (rect, response) =
        ui.allocate_exact_size(vec2(width, RULER_HEIGHT + BAR_HEIGHT + 6.0), Sense::click_and_drag());
    let bar = Rect::from_min_max(
        pos2(rect.left(), rect.top() + RULER_HEIGHT),
        pos2(rect.right(), rect.top() + RULER_HEIGHT + BAR_HEIGHT),
    );
    let x_of = |secs: f32| rect.left() + (secs / duration).clamp(0.0, 1.0) * rect.width();
    let secs_of = |x: f32| ((x - rect.left()) / rect.width()).clamp(0.0, 1.0) * duration;

    let painter = ui.painter_at(rect);
    let text_color = ui.visuals().weak_text_color();

    // Ruler
    let with_hours = duration >= 3600.0;
    for i in 0..=4 {
        let fraction = i as f32 / 4.0;
        let x = rect.left() + fraction * rect.width();
        let align = match i {
            0 => Align2::LEFT_TOP,
            4 => Align2::RIGHT_TOP,
            _ => Align2::CENTER_TOP,
        };
        painter.text(
            pos2(x, rect.top()),
            align,
            format_time(fraction * duration, with_hours),
            FontId::proportional(12.0),
            text_color,
        );
        painter.line_segment(
            [pos2(x, bar.top() - 4.0), pos2(x, bar.top())],
            Stroke::new(1.0_f32, text_color),
        );
    }

    // The video. Darker when the parts outside the ranges are not rendered.
    let background = match (outside_ranges_rendered, dark) {
        (true, true) => Color32::from_gray(58),
        (true, false) => Color32::from_gray(205),
        (false, true) => Color32::from_gray(28),
        (false, false) => Color32::from_gray(235),
    };
    painter.rect_filled(bar, 4.0, background);

    for (i, range) in ranges.iter().enumerate() {
        let range_rect = Rect::from_min_max(
            pos2(x_of(range.start_secs), bar.top()),
            pos2(x_of(range.end_secs).max(x_of(range.start_secs) + 2.0), bar.bottom()),
        );
        painter.rect_filled(range_rect, 3.0, range_color(range.hide_choice, dark));
        if range_rect.width() > 18.0 {
            painter.text(
                range_rect.center(),
                Align2::CENTER_CENTER,
                format!("{}", i + 1),
                FontId::proportional(14.0),
                Color32::WHITE,
            );
        }
    }

    // Edges of the ranges that can be dragged
    let mut dragging_edge = false;
    for (i, range) in ranges.iter_mut().enumerate() {
        for edge in 0..2 {
            let secs = if edge == 0 { range.start_secs } else { range.end_secs };
            let handle = Rect::from_center_size(pos2(x_of(secs), bar.center().y), vec2(HANDLE_WIDTH, BAR_HEIGHT));
            let handle_response = ui.interact(handle, ui.id().with(("timeline_edge", i, edge)), Sense::drag());
            if handle_response.hovered() || handle_response.dragged() {
                ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
            }
            if handle_response.dragged() {
                dragging_edge = true;
                if let Some(pointer) = handle_response.interact_pointer_pos() {
                    let new_secs = secs_of(pointer.x);
                    if edge == 0 {
                        range.start_secs = new_secs.min(range.end_secs - MIN_RANGE_SECS).max(0.0);
                    } else {
                        range.end_secs = new_secs.max(range.start_secs + MIN_RANGE_SECS).min(duration);
                    }
                    output.ranges_changed = true;
                }
            }
            painter.rect_filled(
                Rect::from_center_size(handle.center(), vec2(3.0, BAR_HEIGHT - 8.0)),
                1.5,
                Color32::from_white_alpha(if handle_response.hovered() { 255 } else { 150 }),
            );
        }
    }

    // The previewed frame
    if let Some(playhead) = playhead_secs {
        let x = x_of(playhead);
        let color = Color32::from_rgb(255, 170, 60);
        painter.line_segment(
            [pos2(x, bar.top() - 2.0), pos2(x, bar.bottom() + 3.0)],
            Stroke::new(2.0_f32, color),
        );
        painter.add(Shape::convex_polygon(
            vec![
                pos2(x - 5.0, bar.top() - 9.0),
                pos2(x + 5.0, bar.top() - 9.0),
                pos2(x, bar.top() - 2.0),
            ],
            color,
            Stroke::NONE,
        ));
    }

    if !dragging_edge && (response.clicked() || response.dragged()) {
        if let Some(pointer) = response.interact_pointer_pos() {
            output.seek_to_secs = Some(secs_of(pointer.x));
        }
    }
    response.on_hover_text("Click or drag to move the preview. Drag the edge of a range to change it.");

    output
}
