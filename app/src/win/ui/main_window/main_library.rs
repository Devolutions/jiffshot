//! The library: the Recent Captures tray along the bottom (one scrolling
//! row) and, with Library view on, the whole library filling the window
//! (wrapping). Click a capture to open it, Ctrl+click to toggle it, or
//! Shift+click to select a range.

use super::main_common::{
    act, brand_text, choice_box_mapped, command, retain_in_scope, solid, with_lazy_context_menu,
    Ctx, Theme, Tone, ORANGE, TRANSPARENT, WHITE,
};
use crate::library::Selection;
use crate::vm::{LibraryItemFields, LibraryItemViewModel, MainViewModelSink};
use rustolonia::{
    Border, Button, ControlKeyDownEventArgs, Dock, DockPanel, El, Ellipse, FontWeight, Grid,
    HorizontalAlignment, Image, Key, MenuItem, NavigationMethod, NodeRef, Orientation, Panel,
    Result, ScrollBarVisibility, ScrollViewer, Separator, Signal, Slider, StackPanel, Stretch,
    TextBlock, TextBox, ToggleButton, VerticalAlignment, WrapPanel,
};

#[cfg(windows)]
type TileCard = Button;
#[cfg(not(windows))]
type TileCard = Border;

/// The library panel, docked along the bottom.
pub fn library_panel(ctx: &Ctx) -> El<Border> {
    let (s, theme, window_height) = (ctx.sink, ctx.theme, ctx.window_height);
    let expanded = s.library_expanded;
    let small = |button: El<Button>| {
        button
            .padding((8.0, 2.0))
            .font_size(11.0)
            .vertical_alignment(VerticalAlignment::Center)
    };
    let header = Grid::el()
        .dock_panel_dock(Dock::Top)
        .column_definitions("Auto,*,Auto")
        .margin((10.0, 6.0, 10.0, 0.0))
        .child(
            StackPanel::el()
                .visible(move || s.library_selected.get() == 0)
                .grid_column(2)
                .orientation(Orientation::Horizontal)
                .spacing(6.0)
                .vertical_alignment(VerticalAlignment::Center)
                .child(
                    TextBox::el()
                        .width(190.0)
                        .placeholder_text(crate::i18n::text("library.search_placeholder"))
                        .text(s.library_search.two_way())
                        .font_size(11.0)
                        .padding((6.0, 3.0))
                        .min_height(0.0)
                        .height(26.0)
                        .accepts_return(false)
                        .vertical_alignment(VerticalAlignment::Center)
                        .vertical_content_alignment(VerticalAlignment::Center),
                )
                .child(
                    choice_box_mapped(
                        theme,
                        move || s.library_filters.get(),
                        s.library_filter.local(),
                        jiffshot_i18n::library_filter_label,
                    )
                    .min_width(120.0)
                    .font_size(11.0)
                    .vertical_alignment(VerticalAlignment::Center)
                    .tool_tip_tip(crate::i18n::text("library.show_only_tip")),
                )
                .child(
                    choice_box_mapped(
                        theme,
                        move || s.library_sorts.get(),
                        s.library_sort.local(),
                        jiffshot_i18n::library_sort_label,
                    )
                    .min_width(90.0)
                    .font_size(11.0)
                    .vertical_alignment(VerticalAlignment::Center)
                    .tool_tip_tip(crate::i18n::text("library.sort_by_tip")),
                )
                .child(
                    Slider::el()
                        .width(80.0)
                        .minimum(60.0)
                        .maximum(240.0)
                        .value(s.thumb_size.two_way())
                        .vertical_alignment(VerticalAlignment::Center)
                        .tool_tip_tip(crate::i18n::text("library.thumb_size_tip")),
                )
                .child(
                    small(Button::el().content(crate::i18n::text("library.combine")))
                        .command(command(s.combine_selected_enabled.local(), |m| {
                            m.combine_selected()
                        }))
                        .tool_tip_tip(move || {
                            let c = crate::i18n::shortcut_display("Ctrl+click");
                            let sh = crate::i18n::shortcut_display("Shift+click");
                            crate::i18n::tf("library.combine_tip", &[("shortcut_ctrl", &c), ("shortcut_shift", &sh)])
                        }),
                )
                .child(
                    ToggleButton::el()
                        .content(crate::i18n::text("library.view_button"))
                        .checked(expanded.two_way())
                        .padding((8.0, 2.0))
                        .font_size(11.0)
                        .vertical_alignment(VerticalAlignment::Center)
                        .tool_tip_tip(crate::i18n::tip_with_shortcut("library.view_tip", "Ctrl+L")),
                )
                .child(
                    small(Button::el().content(crate::i18n::text("library.open_folder")))
                        .command(command(s.open_library_folder_enabled.local(), |m| {
                            m.open_library_folder()
                        })),
                ),
        )
        .child({
            let actions = StackPanel::el()
                .visible(move || s.library_selected.get() > 0)
                .grid_column(2)
                .orientation(Orientation::Horizontal)
                .spacing(6.0)
                .vertical_alignment(VerticalAlignment::Center)
                .child(
                    TextBlock::el()
                        .text(move || {
                            let n = s.library_selected.get().to_string();
                            crate::i18n::tf("library.selected_count", &[("count", &n)])
                        })
                        .font_size(11.0)
                        .vertical_alignment(VerticalAlignment::Center),
                );
            #[cfg(any(windows, target_os = "macos"))]
            let actions = actions.child(
                small(Button::el().content(move || {
                    let n = s.library_selected.get().to_string();
                    crate::i18n::tf("library.copy_count", &[("count", &n)])
                }))
                .command(act(|| super::main_common::call(|m| m.copy_library_selection())))
                .tool_tip_tip(crate::i18n::tip_with_shortcut("library.copy_tip", "Ctrl+C")),
            );
            actions
                .child(
                    small(Button::el().content(crate::i18n::text("common.delete")))
                        .command(act(|| super::main_common::call(|m| m.delete_library_selection())))
                        .tool_tip_tip(crate::i18n::tip_with_shortcut("library.delete_tip", "Delete")),
                )
                .child(
                    small(Button::el().content(crate::i18n::text("library.combine")))
                        .command(command(s.combine_selected_enabled.local(), |m| {
                            m.combine_selected()
                        })),
                )
                .child(
                    small(Button::el().content(crate::i18n::text("common.clear")))
                        .command(act(|| super::main_common::call(|m| m.clear_library_selection()))),
                )
        })
        .child(
            TextBlock::el()
                .text(crate::i18n::text("library.title"))
                .font_weight(FontWeight::DemiBold)
                .vertical_alignment(VerticalAlignment::Center),
        )
        .child(
            TextBlock::el()
                .grid_column(1)
                .text(s.library_info)
                .margin((10.0, 0.0))
                .foreground(theme.brush(Tone::Muted))
                .font_size(11.0)
                .vertical_alignment(VerticalAlignment::Center)
                .text_trimming("CharacterEllipsis"),
        );
    let keys = move || {
        s.library
            .with(|list| list.iter().map(|item| item.key).collect::<Vec<u64>>())
    };
    let panel = NodeRef::<WrapPanel>::new();
    let tiles = WrapPanel::el()
        .node_ref(panel)
        .orientation(Orientation::Horizontal)
        .margin((10.0, 6.0))
        .item_spacing(8.0)
        .line_spacing(8.0)
        .children_for(
            keys,
            |k: &u64| *k,
            move |key: Signal<u64>| {
                let key = key.get_untracked();
                tile(s, theme, key).with_op(move |_, card| {
                    let arrows = card.subscribe_key_down(move |e| navigate_tile(s, panel, key, e))?;
                    retain_in_scope(vec![arrows])
                })
            },
        );
    Border::el()
        .dock_panel_dock(Dock::Bottom)
        .background(theme.brush(Tone::Tray))
        .border_brush(theme.brush(Tone::Border))
        .border_thickness((0.0, 1.0, 0.0, 0.0))
        .visible(move || s.show_tray.get() || expanded.get())
        // The library view takes the canvas's place; the tray is one row.
        .height(move || {
            if expanded.get() {
                (window_height.get() - 130.0).max(300.0)
            } else {
                76.0 + s.thumb_size.get() * 88.0 / 120.0
            }
        })
        .child(
            DockPanel::el().child(header).child(
                ScrollViewer::el()
                    .horizontal_scroll_bar_visibility(move || {
                        if expanded.get() {
                            ScrollBarVisibility::Disabled
                        } else {
                            ScrollBarVisibility::Auto
                        }
                    })
                    .vertical_scroll_bar_visibility(move || {
                        if expanded.get() {
                            ScrollBarVisibility::Auto
                        } else {
                            ScrollBarVisibility::Disabled
                        }
                    })
                    .horizontal_content_alignment(HorizontalAlignment::Stretch)
                    .vertical_content_alignment(VerticalAlignment::Stretch)
                    .content(
                        Grid::el()
                            // A sibling behind the tiles only receives taps in empty space.
                            .child(Border::el().background(solid(TRANSPARENT)).on_tapped(|_| {
                                crate::app::post(|app| app.clear_library_selection());
                            }))
                            .child(tiles),
                    ),
            ),
        )
}

fn navigate_tile(
    sink: MainViewModelSink,
    panel: NodeRef<WrapPanel>,
    key: u64,
    event: &mut ControlKeyDownEventArgs,
) -> Result<()> {
    if event.handled || !event.key_modifiers.is_empty() {
        return Ok(());
    }
    let step = match event.key {
        Key::Left => -1,
        Key::Right => 1,
        _ => return Ok(()),
    };
    event.handled = true;
    let neighbor = sink.library.with_untracked(|items| {
        let here = items.iter().position(|item| item.key == key)?;
        let next = here.checked_add_signed(step)?;
        Some((next, items.get(next)?.model.clone()))
    });
    if let (Some((index, model)), Some(panel)) = (neighbor, panel.get()) {
        let target = panel.children()?.get(index)?;
        if target.focus_with_navigation_method_and_key_modifiers(
            NavigationMethod::Directional, event.key_modifiers,
        )? {
            model.call(|m| m.open())?;
        }
    }
    Ok(())
}

/// Runs `f` on the library item `key`, when it is still listed.
fn on_item(
    sink: MainViewModelSink,
    key: u64,
    f: impl FnOnce(&mut dyn LibraryItemViewModel) -> Result<()>,
) {
    let model = sink.library.with_untracked(|list| {
        list.iter()
            .find(|item| item.key == key)
            .map(|item| item.model.clone())
    });
    if let Some(model) = model {
        model.run(f);
    }
}

/// A capture's thumbnail, name and tags.
pub(super) fn tile(s: MainViewModelSink, theme: Theme, key: u64) -> El<TileCard> {
    let Some(fields) = s.library.with_untracked(|list| {
        list.iter()
            .find(|item| item.key == key)
            .map(|item| item.fields)
    }) else {
        return TileCard::el();
    };
    let get = move |f: fn(&LibraryItemFields) -> bool| move || fields.with(f);
    let height = move || fields.with(|f| f.thumb_height);
    let thumbnail = Image::el()
        .stretch(Stretch::Uniform)
        .height(height)
        .with_op(move |_, image| {
            // Detach the bitmap immediately when a tile is removed so Avalonia
            // can collect its thumbnail without waiting on the full visual tree.
            struct ImageGuard(Image);
            impl Drop for ImageGuard {
                fn drop(&mut self) {
                    let _ = self.0.set_source("");
                }
            }
            let image = ImageGuard(image.clone());
            let mut loaded = None;
            rustolonia::Effect::new(move || {
                // Thumbnails that are not there yet show nothing (ThumbnailConverter).
                let thumbnail = fields.with(|f| (f.thumbnail.clone(), f.thumbnail_modified));
                if loaded.as_ref() != Some(&thumbnail)
                    && !thumbnail.0.is_empty()
                    && std::path::Path::new(&thumbnail.0).is_file()
                {
                    image.0.set_source(&thumbnail.0)?;
                    loaded = Some(thumbnail);
                }
                Ok(())
            })?;
            Ok(())
        });
    let picture = Panel::el()
        .height(height)
        .min_width(height)
        .child(thumbnail)
        .child(
            TextBlock::el()
                .text("▶")
                .font_size(26.0)
                .foreground(solid(WHITE))
                .horizontal_alignment(HorizontalAlignment::Center)
                .vertical_alignment(VerticalAlignment::Center)
                .visible(move || fields.with(|f| f.kind == "Video")),
        )
        .child(
            TextBlock::el()
                .text("📌")
                .font_size(13.0)
                .horizontal_alignment(HorizontalAlignment::Left)
                .vertical_alignment(VerticalAlignment::Top)
                .visible(get(|f| f.is_pinned))
                .tool_tip_tip(crate::i18n::text("library.pinned_tip")),
        )
        .child(
            Ellipse::el()
                .width(10.0)
                .height(10.0)
                .fill(solid(ORANGE))
                .horizontal_alignment(HorizontalAlignment::Right)
                .vertical_alignment(VerticalAlignment::Top)
                .margin(2.0)
                .visible(get(|f| f.unsaved))
                .tool_tip_tip(crate::i18n::text("library.unsaved_tip")),
        )
        .child(
            TextBlock::el()
                .text(move || fields.with(|f| f.selection_order.to_string()))
                .font_size(12.0)
                .font_weight(FontWeight::Bold)
                .foreground(solid(WHITE))
                .background(move || solid(brand_text(theme)))
                .padding((5.0, 2.0))
                .horizontal_alignment(HorizontalAlignment::Right)
                .vertical_alignment(VerticalAlignment::Bottom)
                .visible(get(|f| f.is_selected)),
        );
    let content = StackPanel::el()
        .spacing(3.0)
        .child(picture)
        .child(
            TextBlock::el()
                .text(move || fields.with(|f| f.label.clone()))
                .font_size(10.5)
                .font_weight(move || if fields.with(|f| f.is_current) { FontWeight::DemiBold } else { FontWeight::Normal })
                .horizontal_alignment(HorizontalAlignment::Center)
                .foreground(theme.brush(Tone::Caption))
                .max_width(move || height() * 2.0)
                .text_trimming("CharacterEllipsis"),
        )
        .child(
            TextBlock::el()
                .text(move || fields.with(|f| f.tags.clone()))
                .font_size(9.5)
                .horizontal_alignment(HorizontalAlignment::Center)
                .foreground(theme.brush(Tone::Muted))
                .text_trimming("CharacterEllipsis")
                .max_width(move || height() * 2.0)
                .visible(move || fields.with(|f| !f.tags.is_empty())),
        );
    // A Windows tap can reject a small move that is still below the native
    // drag-out threshold. A release inside the button is still a click.
    #[cfg(windows)]
    let card = Button::el().content(content);
    #[cfg(not(windows))]
    let card = Border::el().child(content);
    let card = card
        .focusable(true)
        .background(theme.brush(Tone::Chip))
        .border_thickness(2.0)
        .border_brush(move || {
            let current_color = brand_text(theme);
            fields.with(|f| {
                solid(if f.is_selected {
                    ORANGE
                } else if f.is_current {
                    current_color
                } else {
                    TRANSPARENT
                })
            })
        })
        .corner_radius(6.0)
        .padding(4.0)
        .tool_tip_tip(move || fields.with(|f| f.info.clone()));
    let tap = move |modifiers| {
        on_item(s, key, |m| m.select(Selection::from_modifiers(modifiers)));
    };
    #[cfg(windows)]
    let card = card.with_op(move |_, button| {
        let entered = button.subscribe_pointer_entered(move |_| {
            fields.with(|f| crate::drag_out::hover(&f.path_identity));
        })?;
        let exited = button.subscribe_pointer_exited(move |_| {
            fields.with(|f| crate::drag_out::leave(&f.path_identity));
        })?;
        let clicked = button.subscribe_click(move |_| {
            use rustolonia::KeyModifiers;
            use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_SHIFT};
            // Click has no modifier payload; read the state for this input message.
            // SAFETY: GetKeyState accepts the virtual-key code and takes no pointers.
            let (ctrl, shift) = unsafe { (GetKeyState(VK_CONTROL as i32), GetKeyState(VK_SHIFT as i32)) };
            let mut modifiers = KeyModifiers::from_bits_retain(0);
            if ctrl < 0 {
                modifiers = modifiers | KeyModifiers::CONTROL;
            }
            if shift < 0 {
                modifiers = modifiers | KeyModifiers::SHIFT;
            }
            tap(modifiers);
        })?;
        retain_in_scope(vec![entered, exited, clicked])
    });
    #[cfg(target_os = "linux")]
    let card = card.with_op(move |_, border| {
        let tapped = border.subscribe_tapped(move |args| tap(args.key_modifiers))?;
        retain_in_scope(vec![tapped])
    });
    #[cfg(target_os = "macos")]
    let card = {
        use std::sync::atomic::{AtomicI64, Ordering};
        use std::sync::Arc;

        let path = fields.with_untracked(|f| f.path_identity.clone());
        let suppress_tap = Arc::new(AtomicI64::new(0));
        card.with_op(move |_, control| {
            let tap_state = suppress_tap.clone();
            let tapped = control.subscribe_tapped(move |args| {
                if tap_state.load(Ordering::Acquire) != 0 {
                    return;
                }
                tap(args.key_modifiers);
            })?;
            crate::file_drag_macos::register_tile(control, path, suppress_tap, tapped)
        })
    };
    with_lazy_context_menu(card, move || {
        let on = move |f: fn(&mut dyn LibraryItemViewModel) -> Result<()>| {
            act(move || on_item(s, key, f))
        };
        vec![
            MenuItem::el()
                .header(move || {
                    let lang = crate::i18n::current();
                    let count = if fields.with(|f| f.is_selected) {
                        s.library_selected.get().max(0) as usize
                    } else {
                        1
                    };
                    let shortcut = if cfg!(any(windows, target_os = "macos"))
                        && s.library_expanded.get()
                    {
                        format!(" ({})", crate::i18n::shortcut_display("Ctrl+C"))
                    } else {
                        String::new()
                    };
                    jiffshot_i18n::tpf_for(
                        lang,
                        "library.ctx.copy_one",
                        "library.ctx.copy_other",
                        count,
                        &[("shortcut", &shortcut)],
                    )
                })
                .command(on(|m| m.copy()))
                .into(),
            MenuItem::el()
                .header(crate::i18n::text("library.ctx.copy_paths"))
                .command(on(|m| m.copy_file_paths()))
                .into(),
            Separator::el().into(),
            MenuItem::el()
                .header(crate::i18n::text("library.ctx.pin_unpin"))
                .command(on(|m| m.toggle_pin()))
                .into(),
            MenuItem::el()
                .header(crate::i18n::text("common.rename"))
                .item(edit_row(
                    s,
                    key,
                    "",
                    move || fields.with(|f| f.new_name.clone()),
                    jiffshot_i18n::t("common.rename"),
                    |m, text| m.rename(text),
                ))
                .into(),
            MenuItem::el()
                .header(crate::i18n::text("library.ctx.tags"))
                .item(edit_row(
                    s,
                    key,
                    jiffshot_i18n::t("library.ctx.tags_placeholder"),
                    move || fields.with(|f| f.tag_text.clone()),
                    jiffshot_i18n::t("common.set"),
                    |m, text| m.set_tags(text),
                ))
                .into(),
            MenuItem::el()
                .header(move || {
                    let sc = crate::i18n::shortcut_display("Ctrl+click");
                    crate::i18n::tf(
                        if fields.with(|f| f.is_selected) {
                            "library.ctx.unselect"
                        } else {
                            "library.ctx.select"
                        },
                        &[("shortcut", &sc)],
                    )
                })
                .command(on(|m| m.toggle_select()))
                .into(),
            MenuItem::el()
                .header(crate::i18n::text("library.ctx.clear_selection"))
                .visible(move || s.library_selected.get() > 0)
                .command(act(|| super::main_common::call(|m| m.clear_library_selection())))
                .into(),
            MenuItem::el()
                .header(crate::i18n::text("library.ctx.show_in_folder"))
                .command(on(|m| m.show_in_folder()))
                .into(),
            Separator::el().into(),
            MenuItem::el()
                .header(crate::i18n::text("library.ctx.close_from_tray"))
                .command(on(|m| m.close()))
                .into(),
            MenuItem::el()
                .header(move || {
                    let lang = crate::i18n::current();
                    let count = if fields.with(|f| f.is_selected) {
                        s.library_selected.get().max(0) as usize
                    } else {
                        1
                    };
                    let shortcut = if s.library_expanded.get() {
                        format!(" ({})", crate::i18n::shortcut_display("Delete"))
                    } else {
                        String::new()
                    };
                    jiffshot_i18n::tpf_for(
                        lang,
                        "library.ctx.delete_one",
                        "library.ctx.delete_other",
                        count,
                        &[("shortcut", &shortcut)],
                    )
                })
                .command(on(|m| m.delete()))
                .into(),
        ]
    })
}

/// A submenu row with a text box and a button that sends its text.
fn edit_row(
    s: MainViewModelSink,
    key: u64,
    placeholder: &str,
    text: impl FnMut() -> String + 'static,
    label: &str,
    send: fn(&mut dyn LibraryItemViewModel, String) -> Result<()>,
) -> El<MenuItem> {
    let field = rustolonia::NodeRef::<TextBox>::new();
    let row = StackPanel::el()
        .orientation(Orientation::Horizontal)
        .spacing(6.0)
        .child(
            TextBox::el()
                .width(200.0)
                .placeholder_text(placeholder.to_owned())
                .text(text)
                .node_ref(field),
        )
        .child(Button::el().content(label.to_owned()).command(act(move || {
            let text = field
                .get()
                .and_then(|f| f.text().ok().flatten())
                .unwrap_or_default();
            on_item(s, key, |m| send(m, text));
        })));
    MenuItem::el().header(row).stays_open_on_click(true)
}
