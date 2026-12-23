//! The bars along the bottom: the status bar with undo, redo and the zoom
//! controls, the narration bar, and the video controls.

use super::main_common::{bar, choice_box_mapped, command, one_way_toggle, rule, solid, time_text, Ctx, Tone, RED, WHITE};
use super::super::icons::vector as vicons;
use crate::vm::MainViewModelSink;
use rustolonia::{Border, Button, CheckBox, Dock, DockPanel, El, FontWeight, Orientation, Path, Signal, Slider, StackPanel, TextAlignment, TextBlock, ToggleButton, VerticalAlignment};

/// The zoom slider's range, in percent.
const ZOOM_MIN: f64 = 5.0;
const ZOOM_MAX: f64 = 800.0;

/// The zoom as the window shows it: the slider's percent and the label.
#[derive(Clone, Copy)]
pub struct ZoomView {
    pub percent: Signal<f64>,
    pub text: Signal<String>,
}

impl ZoomView {
    pub fn new() -> Self {
        Self { percent: Signal::new(100.0), text: Signal::new("100%".to_owned()) }
    }

    /// The canvas zoomed to `zoom` (1 = 100%).
    pub fn show(self, zoom: f64) {
        self.text.set_if_changed(format!("{:.0}%", zoom * 100.0));
        self.percent.set_if_changed((zoom * 100.0).clamp(ZOOM_MIN, ZOOM_MAX));
    }
}

/// The status bar.
pub fn status_bar(ctx: &Ctx, zoom: ZoomView) -> El<Border> {
    let (s, theme) = (ctx.sink, ctx.theme);
    let canvas = ctx.canvas_handle();
    let zoom_slider = Slider::el()
        .width(110.0)
        .minimum(ZOOM_MIN)
        .maximum(ZOOM_MAX)
        .vertical_alignment(VerticalAlignment::Center)
        .tool_tip_tip(crate::i18n::text("status.zoom"))
        .value(zoom.percent.two_way())
        .on_value_changed(move |args| {
            // Only the user's moves: the canvas's own zoom comes back here too.
            let canvas = canvas.get();
            if (args.new_value - (canvas.zoom() * 100.0).clamp(ZOOM_MIN, ZOOM_MAX)).abs() > 0.01 {
                canvas.set_zoom(args.new_value / 100.0);
            }
        });
    let zoom_bar = StackPanel::el()
        .dock_panel_dock(Dock::Right)
        .orientation(Orientation::Horizontal)
        .spacing(2.0)
        .vertical_alignment(VerticalAlignment::Center)
        .visible(move || !s.library_expanded.get())
        .child(bar(s.document_info.local()).tool_tip_tip(crate::i18n::text("status.doc_info_tip")).command(command(s.zoom_fit_enabled.local(), |m| m.zoom_fit())))
        .child(rule(theme, (6.0, 4.0)))
        .child(bar("−").tool_tip_tip(crate::i18n::tip_with_shortcut("status.zoom_out_tip", "Ctrl+−")).command(command(s.zoom_out_enabled.local(), |m| m.zoom_out())))
        .child(zoom_slider)
        .child(bar("+").tool_tip_tip(crate::i18n::tip_with_shortcut("status.zoom_in_tip", "Ctrl++")).command(command(s.zoom_in_enabled.local(), |m| m.zoom_in())))
        .child(TextBlock::el().text(zoom.text).vertical_alignment(VerticalAlignment::Center).width(44.0).text_alignment(TextAlignment::Center).font_size(12.0))
        .child(Button::el().content(crate::i18n::text("status.fit")).padding((8.0, 2.0)).min_height(0.0).font_size(12.0).background(solid(super::main_common::TRANSPARENT)).tool_tip_tip(crate::i18n::tip_with_shortcut("status.fit_tip", "Ctrl+Alt+0")).command(command(s.zoom_fit_enabled.local(), |m| m.zoom_fit())))
        .child(Button::el().content(crate::i18n::text("status.actual_size")).padding((8.0, 2.0)).min_height(0.0).font_size(12.0).background(solid(super::main_common::TRANSPARENT)).tool_tip_tip(crate::i18n::tip_with_shortcut("status.actual_size_tip", "Ctrl+0")).command(command(s.zoom_actual_enabled.local(), |m| m.zoom_actual())))
        .child(rule(theme, (6.0, 4.0)))
        .child(
            ToggleButton::el()
                .checked(s.show_tray.two_way())
                .content(move || crate::i18n::t(if s.show_tray.get() { "status.hide_recent" } else { "status.show_recent" }))
                .padding((8.0, 2.0))
                .min_height(0.0)
                .font_size(12.0)
                .tool_tip_tip(crate::i18n::text("status.recent_tip")),
        );
    let history_icon = |path_data: &'static str| {
        Path::el()
            .width(14.0)
            .height(14.0)
            .data(path_data)
            .stroke(move || Some(theme.get(Tone::Text)))
            .stroke_thickness(1.5)
            .vertical_alignment(VerticalAlignment::Center)
    };
    let history = StackPanel::el()
        .dock_panel_dock(Dock::Left)
        .orientation(Orientation::Horizontal)
        .spacing(2.0)
        .vertical_alignment(VerticalAlignment::Center)
        .child(bar(history_icon(vicons::UNDO)).name("UndoButton").automation_properties_name(crate::i18n::text("menu.edit.undo")).tool_tip_tip(crate::i18n::tip_with_shortcut("status.undo_tip", "Ctrl+Z")).command(command(s.undo_enabled.local(), |m| m.undo())))
        .child(bar(history_icon(vicons::REDO)).name("RedoButton").automation_properties_name(crate::i18n::text("menu.edit.redo")).tool_tip_tip(crate::i18n::tip_with_shortcut("status.redo_tip", "Ctrl+Y")).command(command(s.redo_enabled.local(), |m| m.redo())));
    Border::el()
        .dock_panel_dock(Dock::Bottom)
        .background(theme.brush(Tone::Panel))
        .padding((6.0, 3.0))
        .border_brush(theme.brush(Tone::Border))
        .border_thickness((0.0, 1.0, 0.0, 0.0))
        .child(
            DockPanel::el()
                .child(zoom_bar)
                .child(history)
                .child(TextBlock::el().text(s.status).tool_tip_tip(s.status).margin((10.0, 0.0)).vertical_alignment(VerticalAlignment::Center).font_size(12.0).foreground(theme.brush(Tone::Subtle)).text_trimming("CharacterEllipsis")),
        )
}

/// Shown while a narrated video is starting or being recorded.
pub fn narration_bar(sink: MainViewModelSink) -> El<Border> {
    Border::el().dock_panel_dock(Dock::Bottom).background(solid(RED)).padding((10.0, 6.0)).visible(sink.narrating).child(
        StackPanel::el()
            .orientation(Orientation::Horizontal)
            .spacing(10.0)
            .child(TextBlock::el().text(crate::i18n::text("status.narration")).foreground(solid(WHITE)).font_weight(FontWeight::DemiBold).vertical_alignment(VerticalAlignment::Center))
            .child(Button::el().content(crate::i18n::text("status.next_picture")).command(command(sink.narrate_next_enabled.local(), |m| m.narrate_next())))
            .child(Button::el().content(crate::i18n::text("common.finish")).command(command(sink.narrate_finish_enabled.local(), |m| m.narrate_finish()))),
    )
}

/// Playback, trimming and GIF export, while a video is open.
pub fn video_bar(ctx: &Ctx) -> El<Border> {
    let (s, theme) = (ctx.sink, ctx.theme);
    let muted = move || s.muted.get();
    let gif = StackPanel::el()
        .dock_panel_dock(Dock::Bottom)
        .orientation(Orientation::Horizontal)
        .spacing(8.0)
        .margin((0.0, 6.0, 0.0, 0.0))
        .child(TextBlock::el().text(crate::i18n::text("video.gif")).vertical_alignment(VerticalAlignment::Center).foreground(theme.brush(Tone::Muted)))
        .child(Button::el().content(crate::i18n::text("video.export_gif")).command(command(s.export_gif_enabled.local(), |m| m.export_gif())))
        .child(
            choice_box_mapped(
                theme,
                || ["Screen recording", "High motion", "Small file", "Custom"].map(String::from).to_vec(),
                s.gif_preset.local(),
                jiffshot_i18n::gif_preset_name,
            )
            .vertical_alignment(VerticalAlignment::Center)
            .min_width(150.0)
            .tool_tip_tip(crate::i18n::text("video.gif_preset_tip")),
        )
        .child(CheckBox::el().content(crate::i18n::text("video.loop")).checked(s.gif_loop.two_way()).vertical_alignment(VerticalAlignment::Center))
        .child(CheckBox::el().content(crate::i18n::text("video.fade_out")).checked(s.gif_fade.two_way()).vertical_alignment(VerticalAlignment::Center))
        .child(CheckBox::el().content(crate::i18n::text("video.dither")).checked(s.gif_dither.two_way()).vertical_alignment(VerticalAlignment::Center))
        .child(TextBlock::el().text(crate::i18n::text("video.playback")).vertical_alignment(VerticalAlignment::Center).margin((12.0, 0.0, 0.0, 0.0)).foreground(theme.brush(Tone::Muted)))
        .child(one_way_toggle(muted, || super::main_common::call(|m| m.toggle_mute())).content("🔇").tool_tip_tip(crate::i18n::text("video.mute_tip")))
        .child(Slider::el().width(90.0).minimum(0.0).maximum(1.0).value(s.video_volume.two_way()).vertical_alignment(VerticalAlignment::Center).tool_tip_tip(crate::i18n::text("video.volume_tip")));
    let playback = StackPanel::el()
        .dock_panel_dock(Dock::Left)
        .orientation(Orientation::Horizontal)
        .spacing(6.0)
        .child(Button::el().content("◀|").tool_tip_tip(crate::i18n::text("video.prev_frame_tip")).command(command(s.prev_frame_enabled.local(), |m| m.prev_frame())))
        .child(Button::el().width(40.0).content(TextBlock::el().text(move || if s.playing.get() { "⏸" } else { "▶" })).command(command(s.play_pause_enabled.local(), |m| m.play_pause())))
        .child(Button::el().content("|▶").tool_tip_tip(crate::i18n::text("video.next_frame_tip")).command(command(s.next_frame_enabled.local(), |m| m.next_frame())))
        .child(TextBlock::el().vertical_alignment(VerticalAlignment::Center).text(move || format!("{} / {}", time_text(s.video_position.get()), time_text(s.video_duration.get()))));
    let editing = StackPanel::el()
        .dock_panel_dock(Dock::Right)
        .orientation(Orientation::Horizontal)
        .spacing(6.0)
        .child(Button::el().content(crate::i18n::text("video.mark_start")).tool_tip_tip(crate::i18n::text("video.mark_start_tip")).command(command(s.set_trim_start_enabled.local(), |m| m.set_trim_start())))
        .child(Button::el().content(crate::i18n::text("video.mark_end")).tool_tip_tip(crate::i18n::text("video.mark_end_tip")).command(command(s.set_trim_end_enabled.local(), |m| m.set_trim_end())))
        .child(Button::el().content(crate::i18n::text("video.cut_selection")).tool_tip_tip(crate::i18n::tip_with_shortcut("video.cut_selection_tip", "Delete")).command(command(s.cut_selection_enabled.local(), |m| m.cut_selection())))
        .child(Button::el().content("↶").tool_tip_tip(crate::i18n::tip_with_shortcut("video.undo_cut_tip", "Ctrl+Z")).command(command(s.undo_enabled.local(), |m| m.undo())))
        .child(Button::el().content("↷").tool_tip_tip(crate::i18n::tip_with_shortcut("video.redo_cut_tip", "Ctrl+Y")).command(command(s.redo_enabled.local(), |m| m.redo())))
        .child(Button::el().content(move || crate::i18n::t(if s.video_saving.get() { "video.saving" } else { "video.save_video" })).enabled(move || !s.video_saving.get()).tool_tip_tip(crate::i18n::tip_with_shortcut("video.save_video_tip", "Ctrl+S")).command(command(s.save_enabled.local(), |m| m.save())));
    let timeline = StackPanel::el()
        .child(super::video_timeline::timeline(s, theme))
        .child(TextBlock::el().text(s.video_info).font_size(11.0).foreground(theme.brush(Tone::Muted)));
    Border::el()
        .dock_panel_dock(Dock::Bottom)
        // Over the canvas, so the timeline's hover picture can float above it.
        .z_index(1)
        .background(theme.brush(Tone::Panel))
        .padding((10.0, 6.0))
        .border_brush(theme.brush(Tone::Border))
        .border_thickness((0.0, 1.0, 0.0, 0.0))
        .visible(move || s.mode.with(|m| m == "Video"))
        .child(
            DockPanel::el()
                .child(gif)
                .child(DockPanel::el().dock_panel_dock(Dock::Top).child(editing).child(playback))
                .child(timeline),
        )
}
