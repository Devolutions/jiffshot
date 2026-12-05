//! The properties side bar: quick styles, then the sections the model's
//! `panel` lists for the current tool or selection, then Arrange (with a
//! selection) or Canvas color (without).

use super::main_common::{
    act, action, action_box_mapped, bar, chip_key, choice_box, choice_box_mapped, color_brush,
    note_key, run, section_key, solid, value_label, with_lazy_context_menu, Ctx, Theme, Tone,
    ORANGE, TRANSPARENT,
};
use super::super::icons::vector as vicons;
use crate::settings::{clamp_side_bar_width, SIDE_BAR_DEFAULT_WIDTH};
use crate::vm::{MainViewModelSink, QuickStyleViewModel};
use rustolonia::{
    AnyEl, Border, Button, CheckBox, Dock, DockPanel, Effect, El, FontStyle, FontWeight, Grid, GridResizeDirection, GridSplitter, HorizontalAlignment,
    MenuItem, Orientation, Panel, Path, Rectangle, ScrollBarVisibility, ScrollViewer, Separator, Signal, Slider, StackPanel, TextBlock, TextBox,
    TextWrapping, ToggleButton, VerticalAlignment, WrapPanel,
};

/// The swatch colors.
const PALETTE: [&str; 12] = ["#FFE53935", "#FFFF9800", "#FFFFEB3B", "#FF43A047", "#FF1E88E5", "#FF1E6FD9", "#FF8E24AA", "#FFFFFFFF", "#FFBDBDBD", "#FF757575", "#FF22262E", "#FF000000"];

/// The "none" swatch.
const NONE: &str = "#00000000";

const CAPS: [&str; 7] = ["None", "Arrow", "Open arrow", "Dot", "Square", "Diamond", "Taper"];

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// Whether the model's `panel` lists `name`.
fn shows(sink: MainViewModelSink, name: &'static str) -> impl Fn() -> bool + Clone + 'static {
    move || sink.panel.with(|p| p.split(';').any(|s| s == name))
}

/// A section shown while the panel lists `name`.
fn part(sink: MainViewModelSink, name: &'static str) -> El<StackPanel> {
    StackPanel::el().visible(shows(sink, name))
}

/// Color swatches that set `value`, the first one "none" when `with_none`.
fn swatches(value: Signal<String>, with_none: bool) -> El<WrapPanel> {
    let colors = with_none.then_some(NONE).into_iter().chain(PALETTE);
    WrapPanel::el().children_iter(colors.map(|hex| {
        let button = Button::el()
            .width(22.0)
            .height(22.0)
            .min_width(22.0)
            .padding(0.0)
            .margin((0.0, 0.0, 4.0, 4.0))
            .corner_radius(4.0)
            .border_thickness(1.0)
            .border_brush(solid(0x66FFFFFF))
            .background(color_brush(hex))
            .command(super::main_common::act(move || value.set_if_changed(hex.to_owned())));
        let button = if hex == NONE {
            button.content(TextBlock::el().text("∅").font_size(12.0).horizontal_alignment(HorizontalAlignment::Center)).tool_tip_tip(crate::i18n::text("common.none"))
        } else {
            button
        };
        AnyEl::from(button)
    }))
}

/// A slider with its value on the right.
fn slider_row(value: Signal<f64>, min: f64, max: f64) -> El<DockPanel> {
    DockPanel::el().child(value_label(value)).child(Slider::el().minimum(min).maximum(max).value(value.two_way()))
}

/// A color as `#AARRGGBB` text, separated slightly from its swatch palette.
fn hex_box(value: Signal<String>) -> El<TextBox> {
    TextBox::el()
        .text(value.two_way())
        .font_family("Consolas, Cascadia Mono, monospace")
        .margin((0.0, 6.0, 0.0, 0.0))
}

/// Subtle horizontal divider between distinct sections of the Properties panel.
fn panel_divider(theme: Theme) -> El<Border> {
    Border::el()
        .height(1.0)
        .margin((0.0, 14.0, 0.0, 2.0))
        .background(theme.brush(Tone::Border))
}

/// Interactive resize handle docked immediately to the left of [`side_bar`].
/// Dragging adjusts the panel width smoothly (240–520 px) and saves on release;
/// double-clicking restores the 300 px default.
pub fn side_bar_splitter(ctx: &Ctx, live_width: Signal<f64>) -> El<Panel> {
    let (s, theme) = (ctx.sink, ctx.theme);
    let grip = Border::el()
        .width(2.0)
        .height(28.0)
        .corner_radius(1.0)
        .horizontal_alignment(HorizontalAlignment::Center)
        .vertical_alignment(VerticalAlignment::Center)
        .background(theme.brush(Tone::BorderStrong));
    let edge = Border::el()
        .width(1.0)
        .horizontal_alignment(HorizontalAlignment::Right)
        .background(theme.brush(Tone::Border));
    let splitter = GridSplitter::el()
        .name("PropertiesResizeHandle")
        .resize_direction(GridResizeDirection::Columns)
        .horizontal_alignment(HorizontalAlignment::Stretch)
        .vertical_alignment(VerticalAlignment::Stretch)
        .background(solid(TRANSPARENT))
        .tool_tip_tip(crate::i18n::text("panel.resize_tip"))
        .on_drag_delta(move |ev| {
            let next = clamp_side_bar_width(live_width.get_untracked() - ev.vector.x);
            live_width.set_if_changed(next);
        })
        .on_drag_completed(move |_| {
            s.side_bar_width.set_if_changed(live_width.get_untracked());
        })
        .on_double_tapped(move |_| {
            live_width.set_if_changed(SIDE_BAR_DEFAULT_WIDTH);
            s.side_bar_width.set_if_changed(SIDE_BAR_DEFAULT_WIDTH);
        });
    Panel::el()
        .dock_panel_dock(Dock::Right)
        .width(6.0)
        .background(theme.brush(Tone::Panel))
        .visible(s.show_side_bar)
        .child(edge)
        .child(grip)
        .child(splitter)
}

/// The resizable Properties side bar.
pub fn side_bar(ctx: &Ctx, live_width: Signal<f64>) -> El<Border> {
    let (s, theme) = (ctx.sink, ctx.theme);
    let header = Border::el()
        .dock_panel_dock(Dock::Top)
        .border_brush(theme.brush(Tone::Border))
        .border_thickness((0.0, 0.0, 0.0, 1.0))
        .padding((16.0, 8.0, 8.0, 8.0))
        .child(
            DockPanel::el()
                .child(
                    bar(
                        Path::el()
                            .width(12.0)
                            .height(12.0)
                            .data(vicons::CLOSE)
                            .stroke(move || Some(theme.get(Tone::Caption)))
                            .stroke_thickness(1.5),
                    )
                    .name("ClosePropertiesPanel")
                    .automation_properties_name(crate::i18n::text("panel.close_properties"))
                    .dock_panel_dock(Dock::Right)
                    .tool_tip_tip(crate::i18n::text("panel.close_properties"))
                    .command(act(move || s.show_side_bar.set(false))),
                )
                .child(
                    TextBlock::el()
                        .text(move || {
                            let lang = crate::i18n::current();
                            if s.selection.with(String::is_empty) {
                                s.tool.with(|tool| jiffshot_i18n::tool_caption(lang, tool))
                            } else {
                                s.selection.with(|sel| jiffshot_i18n::tool_caption(lang, sel))
                            }
                        })
                        .font_size(15.0)
                        .font_weight(FontWeight::DemiBold)
                        .vertical_alignment(VerticalAlignment::Center),
                ),
        );
    let content = StackPanel::el()
        .margin((16.0, 4.0, 16.0, 20.0))
        .child(quick_styles(s, theme))
        .child(variant_section(s, theme))
        .child(
            part(s, "region")
                .child(section_key(theme, "panel.image_region"))
                .child(chip_key("panel.copy_background").tool_tip_tip(crate::i18n::text("panel.copy_background_tip")).command(action("copy-background"))),
        )
        .child(
            part(s, "tails")
                .child(section_key(theme, "panel.tails"))
                .child(WrapPanel::el().child(chip_key("panel.add_tail").tool_tip_tip(crate::i18n::text("panel.add_tail_tip")).command(action("tail:add"))).child(chip_key("panel.remove_tail").command(action("tail:remove")))),
        )
        .child(zone_section(s, theme))
        .child(part(s, "backfill").child(section_key(theme, "panel.background_fill")).child(choice_box_mapped(theme, || strings(&["Auto-fill", "Transparent", "Color"]), s.background_fill.local(), jiffshot_i18n::backfill_name).horizontal_alignment(HorizontalAlignment::Stretch).tool_tip_tip(crate::i18n::text("panel.background_fill_tip"))))
        .child(
            part(s, "text").child(section_key(theme, "panel.text")).child(
                TextBox::el()
                    .text(s.text.two_way())
                    .accepts_return(true)
                    .text_wrapping(TextWrapping::Wrap)
                    .min_height(68.0)
                    .max_height(220.0)
                    .placeholder_text(crate::i18n::text("panel.text_placeholder"))
                    .node_ref(ctx.text_editor),
            ),
        )
        .child(font_section(s, theme))
        .child(text_options(s, theme))
        .child(part(s, "textcolor").child(section_key(theme, "panel.text_color")).child(swatches(s.text_color.local(), false)).child(hex_box(s.text_color.local())))
        .child(part(s, "stroke").child(section_key(theme, "panel.outline_color")).child(swatches(s.stroke_color.local(), false)).child(hex_box(s.stroke_color.local())))
        .child(part(s, "fill").child(section_key(theme, "panel.fill_color")).child(swatches(s.fill_color.local(), true)).child(hex_box(s.fill_color.local())))
        .child(
            part(s, "gradient").child(section_key(theme, "panel.gradient")).child(swatches(s.fill2.local(), true)).child(
                DockPanel::el()
                    .margin((0.0, 4.0, 0.0, 0.0))
                    .child(CheckBox::el().content(crate::i18n::text("panel.radial")).checked(s.gradient_radial.two_way()).margin((8.0, 0.0, 0.0, 0.0)).dock_panel_dock(Dock::Right))
                    .child(Slider::el().minimum(0.0).maximum(360.0).value(s.gradient_angle.two_way()).tool_tip_tip(crate::i18n::text("panel.gradient_angle_tip"))),
            ),
        )
        .child(part(s, "width").child(section_key(theme, "panel.width")).child(slider_row(s.stroke_width.local(), 0.0, 60.0)))
        .child(
            part(s, "caps")
                .child(section_key(theme, "panel.ends"))
                .child(
                    Grid::el()
                        .column_definitions("*,8,*")
                        .child(choice_box_mapped(theme, || strings(&CAPS), s.start_cap.local(), jiffshot_i18n::cap_name).grid_column(0).horizontal_alignment(HorizontalAlignment::Stretch))
                        .child(choice_box_mapped(theme, || strings(&CAPS), s.end_cap.local(), jiffshot_i18n::cap_name).grid_column(2).horizontal_alignment(HorizontalAlignment::Stretch)),
                )
                .child(section_key(theme, "panel.head_size"))
                .child(slider_row(s.head_size.local(), 0.3, 4.0)),
        )
        .child(part(s, "dash").child(section_key(theme, "panel.line_style")).child(choice_box_mapped(theme, || strings(&["Solid", "Dash", "Dot"]), s.dash.local(), jiffshot_i18n::dash_name).horizontal_alignment(HorizontalAlignment::Stretch)))
        .child(amount_section(s, theme))
        .child(part(s, "opacity").child(section_key(theme, "panel.opacity")).child(slider_row(s.opacity.local(), 5.0, 100.0)))
        .child(part(s, "rotation").child(section_key(theme, "panel.rotation")).child(slider_row(s.rotation.local(), 0.0, 360.0)))
        .child(shadow_section(s, theme))
        .child(arrange_section(s, theme))
        .child(
            StackPanel::el()
                .visible(move || s.selection.with(String::is_empty))
                .child(panel_divider(theme))
                .child(section_key(theme, "panel.canvas_color"))
                .child(swatches(s.canvas_color.local(), true))
                .child(chip_key("panel.expand_canvas").margin((0.0, 6.0, 0.0, 0.0)).command(super::main_common::command(s.expand_canvas_enabled.local(), |m| m.expand_canvas()))),
        );
    Border::el()
        .name("PropertiesPanel")
        .dock_panel_dock(Dock::Right)
        .width(live_width)
        .background(theme.brush(Tone::Panel))
        .visible(s.show_side_bar)
        .with_op(move |_, _| {
            Effect::new(move || {
                live_width.set_if_changed(clamp_side_bar_width(s.side_bar_width.get()));
                Ok(())
            })?;
            Ok(())
        })
        .child(
            DockPanel::el()
                .child(header)
                .child(ScrollViewer::el().vertical_scroll_bar_visibility(ScrollBarVisibility::Auto).content(content)),
        )
}

/// Quick styles: one-click styles for the current tool.
fn quick_styles(s: MainViewModelSink, theme: Theme) -> El<StackPanel> {
    let keys = move || s.quick_styles.with(|list| list.iter().map(|q| q.key).collect::<Vec<u64>>());
    StackPanel::el()
        .visible(move || s.quick_styles.with(|l| !l.is_empty()) || s.panel.with(|p| !p.is_empty()))
        .child(section_key(theme, "panel.quick_styles"))
        .child(WrapPanel::el().children_for(keys, |k: &u64| *k, move |key: Signal<u64>| quick_style(s, theme, key.get_untracked())))
        .child(
            WrapPanel::el()
                .margin((0.0, 4.0, 0.0, 2.0))
                .child(chip_key("panel.save_style").command(super::main_common::command(s.save_quick_style_enabled.local(), |m| m.save_quick_style())))
                .child(
                    action_box_mapped(
                        theme,
                        move || s.template_themes.get(),
                        |name| run(format!("style-theme:{name}")),
                        jiffshot_i18n::template_theme_name,
                    )
                    .placeholder_text(crate::i18n::text("panel.theme_placeholder"))
                    .min_width(94.0)
                    .font_size(11.0)
                    .tool_tip_tip(crate::i18n::text("panel.theme_tip"))
                    .margin((0.0, 0.0, 6.0, 6.0)),
                )
                .child(chip_key("common.reset").tool_tip_tip(crate::i18n::text("panel.reset_styles_tip")).command(action("style-theme:reset"))),
        )
        .child(note_key(theme, "panel.quick_styles_note").font_size(10.5))
        .child(panel_divider(theme))
}

/// Runs `f` on the quick style `key`, when it is still listed.
fn on_quick_style(sink: MainViewModelSink, key: u64, f: fn(&mut dyn QuickStyleViewModel) -> rustolonia::Result<()>) {
    let model = sink.quick_styles.with_untracked(|list| list.iter().find(|q| q.key == key).map(|q| q.model.clone()));
    if let Some(model) = model {
        model.run(f);
    }
}

fn quick_style(s: MainViewModelSink, theme: Theme, key: u64) -> AnyEl {
    let Some(fields) = s.quick_styles.with_untracked(|list| list.iter().find(|q| q.key == key).map(|q| q.fields)) else {
        return Panel::el().into();
    };
    let on = move |f: fn(&mut dyn QuickStyleViewModel) -> rustolonia::Result<()>| super::main_common::act(move || on_quick_style(s, key, f));
    let button = Button::el()
        .width(44.0)
        .height(36.0)
        .margin((0.0, 0.0, 6.0, 6.0))
        .padding(0.0)
        .corner_radius(6.0)
        .tool_tip_tip(move || fields.with(|f| f.name.clone()))
        .background(theme.brush(Tone::Well))
        .command(on(|m| m.apply()))
        .content(
            Panel::el()
                .child(
                    Border::el()
                        .width(34.0)
                        .height(26.0)
                        .corner_radius(4.0)
                        .border_thickness(3.0)
                        .background(move || fields.with(|f| color_brush(&f.fill)))
                        .border_brush(move || fields.with(|f| color_brush(&f.stroke)))
                        .child(
                            TextBlock::el()
                                .text("Aa")
                                .font_size(11.0)
                                .font_weight(FontWeight::Bold)
                                .horizontal_alignment(HorizontalAlignment::Center)
                                .vertical_alignment(VerticalAlignment::Center)
                                .foreground(move || fields.with(|f| color_brush(&f.text_color))),
                        ),
                )
                .child(
                    TextBlock::el()
                        .text("★")
                        .font_size(10.0)
                        .foreground(solid(ORANGE))
                        .horizontal_alignment(HorizontalAlignment::Right)
                        .vertical_alignment(VerticalAlignment::Top)
                        .margin((0.0, -2.0, -2.0, 0.0))
                        .visible(move || fields.with(|f| f.is_favorite)),
                ),
        );
    with_lazy_context_menu(button, move || {
        vec![
            MenuItem::el().header(crate::i18n::text("panel.style.favorite")).command(on(|m| m.toggle_favorite())).into(),
            MenuItem::el().header(crate::i18n::text("panel.style.move_earlier")).command(on(|m| m.move_earlier())).into(),
            MenuItem::el().header(crate::i18n::text("panel.style.move_later")).command(on(|m| m.move_later())).into(),
            Separator::el().into(),
            MenuItem::el().header(crate::i18n::text("common.delete")).command(on(|m| m.delete())).into(),
        ]
    })
    .into()
}

fn variant_section(s: MainViewModelSink, theme: Theme) -> El<StackPanel> {
    part(s, "variant")
        .child(section_key(theme, "panel.type"))
        .child(choice_box_mapped(theme, move || s.variants.get(), s.variant.local(), jiffshot_i18n::variant_name).horizontal_alignment(HorizontalAlignment::Stretch))
        .child(chip_key("panel.add_stamps").margin((0.0, 6.0, 0.0, 0.0)).visible(move || s.tool.with(|t| t == "Stamp") && s.selection.with(String::is_empty)).command(action("add-stamp")))
}

fn zone_section(s: MainViewModelSink, theme: Theme) -> El<StackPanel> {
    let zone_toggle = |key: &'static str, fit: bool| {
        super::main_common::one_way_toggle(move || s.zone_fit.get() == fit, move || run(format!("zone-fit:{}", u8::from(fit))))
            .content(crate::i18n::text(key))
            .padding((8.0, 3.0))
            .margin((0.0, 0.0, 4.0, 4.0))
            .font_size(11.5)
    };
    part(s, "zone")
        .child(section_key(theme, "panel.drop_zone"))
        .child(note_key(theme, if cfg!(target_os = "macos") { "panel.drop_zone_note_mac" } else { "panel.drop_zone_note_win" }).margin((0.0, 0.0, 0.0, 6.0)))
        .child(
            WrapPanel::el()
                .child(zone_toggle("panel.zone_fill", false).tool_tip_tip(crate::i18n::text("panel.zone_fill_tip")))
                .child(zone_toggle("panel.zone_fit", true).tool_tip_tip(crate::i18n::text("panel.zone_fit_tip")))
                .child(chip_key("panel.choose_image").command(action("zone-pick")))
                .child(chip_key("panel.swap").tool_tip_tip(crate::i18n::text("panel.swap_tip")).command(action("zone-swap")))
                .child(chip_key("panel.empty").command(action("zone-empty"))),
        )
}

fn font_section(s: MainViewModelSink, theme: Theme) -> El<StackPanel> {
    let align = |key: &'static str, value: &'static str| chip_key(key).command(super::main_common::act(move || s.align.set_if_changed(value.to_owned())));
    part(s, "font")
        .child(section_key(theme, "panel.font"))
        .child(choice_box(theme, move || s.fonts.get(), s.font_family.local()).horizontal_alignment(HorizontalAlignment::Stretch))
        .child(slider_row(s.font_size.local(), 6.0, 160.0).margin((0.0, 6.0, 0.0, 0.0)))
        .child(
            StackPanel::el()
                .orientation(Orientation::Horizontal)
                .spacing(4.0)
                .child(ToggleButton::el().content(crate::i18n::text("panel.bold_short")).font_weight(FontWeight::Bold).width(34.0).checked(s.bold.two_way()))
                .child(ToggleButton::el().content(crate::i18n::text("panel.italic_short")).font_style(FontStyle::Italic).width(34.0).checked(s.italic.two_way()))
                .child(Rectangle::el().width(8.0))
                .child(align("panel.align_left", "Left"))
                .child(align("panel.align_center", "Center"))
                .child(align("panel.align_right", "Right")),
        )
}

fn text_options(s: MainViewModelSink, theme: Theme) -> El<StackPanel> {
    part(s, "textopts")
        .child(
            StackPanel::el()
                .orientation(Orientation::Horizontal)
                .spacing(4.0)
                .margin((0.0, 6.0, 0.0, 0.0))
                .child(ToggleButton::el().content(crate::i18n::text("panel.underline_short")).width(34.0).checked(s.underline.two_way()).tool_tip_tip(crate::i18n::text("panel.underline_tip")))
                .child(ToggleButton::el().content(crate::i18n::text("panel.strike_short")).width(34.0).checked(s.strike.two_way()).tool_tip_tip(crate::i18n::text("panel.strike_tip")))
                .child(choice_box_mapped(theme, || strings(&["Top", "Middle", "Bottom"]), s.v_align.local(), jiffshot_i18n::valign_name).width(110.0).tool_tip_tip(crate::i18n::text("panel.valign_tip"))),
        )
        .child(section_key(theme, "panel.letter_outline"))
        .child(swatches(s.outline_color.local(), true))
        .child(slider_row(s.outline_width.local(), 0.0, 12.0))
        .child(section_key(theme, "panel.padding"))
        .child(slider_row(s.padding.local(), -1.0, 60.0))
}

/// The Amount slider's range for the current tool's amount.
fn amount_range(label: &str) -> (f64, f64, f64) {
    match label {
        "Tolerance" => (0.0, 100.0, 1.0),
        "Zoom" => (1.0, 6.0, 0.1),
        "Dim" => (0.0, 1.0, 0.05),
        "Smoothing" => (0.0, 10.0, 1.0),
        _ => (1.0, 60.0, 1.0),
    }
}

fn amount_section(s: MainViewModelSink, theme: Theme) -> El<StackPanel> {
    let range = move || s.amount_label.with(|l| amount_range(l));
    part(s, "amount")
        .child(
            TextBlock::el()
                .text(move || {
                    let lang = crate::i18n::current();
                    s.amount_label.with(|l| jiffshot_i18n::amount_label(lang, l).to_uppercase())
                })
                .font_size(11.0)
                .font_weight(FontWeight::DemiBold)
                .foreground(theme.brush(Tone::Muted))
                .margin((0.0, 10.0, 0.0, 4.0)),
        )
        .child(
            DockPanel::el().child(value_label(s.amount.local())).child(
                Slider::el()
                    .minimum(move || range().0)
                    .maximum(move || range().1)
                    .small_change(move || range().2)
                    .value(s.amount.two_way()),
            ),
        )
}

fn shadow_section(s: MainViewModelSink, theme: Theme) -> El<StackPanel> {
    let on = shows(s, "shadow");
    part(s, "shadow")
        .child(panel_divider(theme))
        .child(CheckBox::el().content(crate::i18n::text("panel.drop_shadow")).checked(s.shadow.two_way()).margin((0.0, 10.0, 0.0, 0.0)))
        .child(
            StackPanel::el()
                .visible(move || on() && s.shadow.get())
                .child(section_key(theme, "panel.shadow_direction"))
                .child(slider_row(s.shadow_angle.local(), 0.0, 360.0))
                .child(section_key(theme, "panel.distance"))
                .child(slider_row(s.shadow_distance.local(), 0.0, 40.0))
                .child(section_key(theme, "panel.softness"))
                .child(slider_row(s.shadow_blur.local(), 0.0, 30.0))
                .child(hex_box(s.shadow_color.local()).tool_tip_tip(crate::i18n::text("panel.shadow_color_tip"))),
        )
}

fn arrange_section(s: MainViewModelSink, theme: Theme) -> El<StackPanel> {
    use super::main_common::command;
    let align = |label: &str, tip_key: &'static str, how: &str| {
        Button::el()
            .content(label.to_owned())
            .padding((8.0, 3.0))
            .margin((0.0, 0.0, 4.0, 4.0))
            .font_size(11.5)
            .tool_tip_tip(crate::i18n::text(tip_key))
            .automation_properties_name(crate::i18n::text(tip_key))
            .command(action(format!("align:{how}")))
    };
    StackPanel::el()
        .visible(move || s.selection.with(|t| !t.is_empty()))
        .child(panel_divider(theme))
        .child(section_key(theme, "panel.arrange"))
        .child(
            WrapPanel::el()
                .child(chip_key("panel.front").command(command(s.bring_to_front_enabled.local(), |m| m.bring_to_front())))
                .child(chip_key("panel.forward").command(command(s.bring_forward_enabled.local(), |m| m.bring_forward())))
                .child(chip_key("panel.backward").command(command(s.send_backward_enabled.local(), |m| m.send_backward())))
                .child(chip_key("panel.back").command(command(s.send_to_back_enabled.local(), |m| m.send_to_back())))
                .child(chip_key("panel.duplicate").command(command(s.duplicate_enabled.local(), |m| m.duplicate())))
                .child(
                    chip_key("common.delete")
                        .visible(move || !s.library_expanded.get())
                        .command(command(s.delete_enabled.local(), |m| m.delete())),
                )
                .child(chip_key("panel.group").command(command(s.group_enabled.local(), |m| m.group())))
                .child(chip_key("panel.ungroup").command(command(s.ungroup_enabled.local(), |m| m.ungroup())))
                .child(chip_key("panel.flatten").command(command(s.flatten_selected_enabled.local(), |m| m.flatten_selected()))),
        )
        .child(section_key(theme, "panel.alignment"))
        .child(
            WrapPanel::el()
                .child(align("⇤", "panel.align.left_tip", "left"))
                .child(align("↔", "panel.align.center_h_tip", "center"))
                .child(align("⇥", "panel.align.right_tip", "right"))
                .child(align("⤒", "panel.align.top_tip", "top"))
                .child(align("↕", "panel.align.center_v_tip", "middle"))
                .child(align("⤓", "panel.align.bottom_tip", "bottom")),
        )
}
