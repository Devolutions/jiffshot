//! The editor's menu bar (the view-model schema's menu tree plus what
//! `MainWindow.BuildMenus` added: Trim, Resize image, Canvas color and
//! Effects in Image, a Share menu, View ▸ Pixel grid, Edit ▸ Preferences and
//! Help) and the toolbar's Create ▾ and Share ▾ menus.
//!
//! The same definitions drive the native macOS menu bar and in-window menus
//! elsewhere, including shortcuts and the model's `<command>_enabled` values.

use crate::ui::dialogs;
use super::main_common::{act, action, command, file_name, reactive_items, run, Call, Ctx};
use super::main_tools::grouped_effects;
use super::menu_entry::MenuEntry;
use crate::vm::MainViewModelSink;
use rustolonia::{AnyEl, AppScope, Command, El, MenuFlyout, MenuItem, MenuItemToggleType, Result, Separator, Signal, TextBox, Variant, Window};
#[cfg(not(target_os = "macos"))]
use rustolonia::Menu;

/// At most this many recent files are listed.
const RECENT_FILES_SHOWN: usize = 10;

/// Image ▸ Canvas color.
const CANVAS_COLORS: [(&str, &str); 12] = [
    ("Transparent", "#00000000"),
    ("White", "#FFFFFFFF"),
    ("Light gray", "#FFBDBDBD"),
    ("Gray", "#FF757575"),
    ("Charcoal", "#FF22262E"),
    ("Black", "#FF000000"),
    ("Red", "#FFE53935"),
    ("Orange", "#FFFF9800"),
    ("Yellow", "#FFFFEB3B"),
    ("Green", "#FF43A047"),
    ("Blue", "#FF1E88E5"),
    ("Purple", "#FF8E24AA"),
];

/// A localized menu item that runs `command`, with an optional shortcut.
fn item_key(key: &'static str, command: Command, gesture: Option<&str>) -> MenuEntry {
    MenuEntry::action_key(key, command, gesture)
}

/// A localized menu item for a view-model command.
fn cmd_key(key: &'static str, enabled: Signal<bool>, f: Call, gesture: Option<&str>) -> MenuEntry {
    item_key(key, command(enabled, f), gesture).enabled(enabled)
}

/// A localized check item that flips `value` (a writable property).
fn toggle_key(key: &'static str, value: Signal<bool>) -> MenuEntry {
    item_key(key, act(move || value.set(!value.get_untracked())), None).checked(value)
}

/// A localized submenu.
fn submenu_key(key: &'static str, items: Vec<MenuEntry>) -> MenuEntry {
    MenuEntry::submenu_key(key, items)
}

fn sep() -> MenuEntry {
    MenuEntry::Separator
}

/// The menu bar.
#[cfg(not(target_os = "macos"))]
pub fn menu_bar(ctx: &Ctx) -> El<Menu> {
    Menu::el().items_iter(editor_menus(ctx).into_iter().map(AnyEl::from))
}

fn editor_menus(ctx: &Ctx) -> Vec<MenuEntry> {
    vec![file_menu(ctx), edit_menu(ctx), image_menu(ctx), share_menu(ctx), tools_menu(ctx), view_menu(ctx), video_menu(ctx), help_menu(ctx)]
}

#[cfg(target_os = "macos")]
pub fn install_native(ctx: &Ctx, window: &Window) -> Result<()> {
    let menu = super::menu_entry::native_menu(&ctx.scope, editor_menus(ctx))?;
    ctx.scope.set_window_menu(window, Some(&menu))?;
    let about = ctx.scope.clone();
    let application = super::menu_entry::native_menu(
        &ctx.scope,
        vec![
            item_key("app.about_title", act(move || with_owner(&about, dialogs::about)), None),
            sep(),
            item_key("menu.app.settings", action("prefs:editor"), Some("Ctrl+OemComma")),
        ],
    )?;
    ctx.scope.set_application_menu(Some(&application))
}

fn file_menu(ctx: &Ctx) -> MenuEntry {
    let s = ctx.sink;
    submenu_key(
        "menu.file",
        vec![
            cmd_key("menu.file.new_capture", s.new_capture_enabled.local(), |m| m.new_capture(), Some("Ctrl+Shift+N")),
            cmd_key("menu.file.capture_window", s.open_capture_window_enabled.local(), |m| m.open_capture_window(), None),
            cmd_key("menu.file.record_video", s.record_video_enabled.local(), |m| m.record_video(), None),
            cmd_key("menu.file.new_image", s.new_image_enabled.local(), |m| m.new_image(), Some("Ctrl+N")),
            cmd_key("menu.file.new_from_clipboard", s.new_from_clipboard_enabled.local(), |m| m.new_from_clipboard(), Some("Ctrl+Shift+V")),
            cmd_key("menu.file.open", s.open_enabled.local(), |m| m.open(), Some("Ctrl+O")),
            open_recent(s),
            cmd_key("menu.file.combine_images", s.combine_images_enabled.local(), |m| m.combine_images(), None),
            sep(),
            cmd_key("menu.file.save", s.save_enabled.local(), |m| m.save(), Some("Ctrl+S")),
            cmd_key("menu.file.save_as", s.save_as_enabled.local(), |m| m.save_as(), Some("Ctrl+Shift+S")),
            cmd_key("menu.file.export", s.export_enabled.local(), |m| m.export(), Some("Ctrl+E")),
            cmd_key("menu.file.copy_image", s.copy_image_enabled.local(), |m| m.copy_image(), Some("Ctrl+Shift+C")),
            cmd_key("menu.file.print", s.print_enabled.local(), |m| m.print(), Some("Ctrl+P")),
            cmd_key("menu.file.duplicate_file", s.duplicate_file_enabled.local(), |m| m.duplicate_file(), Some("Ctrl+Shift+D")),
            cmd_key("menu.file.close", s.close_file_enabled.local(), |m| m.close_file(), Some("Ctrl+W")),
            cmd_key("menu.file.delete_file", s.delete_file_enabled.local(), |m| m.delete_file(), Some("Ctrl+Delete")),
            sep(),
            cmd_key("menu.file.open_library", s.open_library_folder_enabled.local(), |m| m.open_library_folder(), None),
            #[cfg(not(target_os = "macos"))]
            cmd_key("menu.file.exit", s.exit_enabled.local(), |m| m.exit(), Some("Ctrl+Q")),
        ],
    )
}

/// File ▸ Open recent: the recent files by name, newest first.
fn open_recent(sink: MainViewModelSink) -> MenuEntry {
    let enabled = sink.open_recent_file_enabled;
    MenuEntry::dynamic_key("menu.file.open_recent", move || sink.recent_files.get(), move |files| {
        if files.is_empty() {
            return vec![MenuEntry::disabled_key("menu.file.no_recent")];
        }
        files
            .iter()
            .take(RECENT_FILES_SHOWN)
            .map(|uri| {
                let name = file_name(uri);
                let uri = uri.clone();
                let open = move |_: Variant| {
                    let uri = uri.clone();
                    crate::ui::main().model.run(move |m| m.open_recent_file(uri));
                    Ok(())
                };
                let command = Command::with_can_execute(enabled, open.clone()).unwrap_or_else(|_| Command::new(open));
                MenuEntry::action(&name, command, None).enabled(enabled.local())
            })
            .collect()
    })
}

fn edit_menu(ctx: &Ctx) -> MenuEntry {
    let s = ctx.sink;
    submenu_key(
        "menu.edit",
        vec![
            cmd_key("menu.edit.undo", s.undo_enabled.local(), |m| m.undo(), Some("Ctrl+Z")),
            cmd_key("menu.edit.redo", s.redo_enabled.local(), |m| m.redo(), Some("Ctrl+Y")),
            sep(),
            cmd_key("menu.edit.cut", s.cut_enabled.local(), |m| m.cut(), Some("Ctrl+X")),
            cmd_key("menu.edit.copy", s.copy_enabled.local(), |m| m.copy(), Some("Ctrl+C")),
            cmd_key("menu.edit.paste", s.paste_enabled.local(), |m| m.paste(), Some("Ctrl+V")),
            cmd_key("menu.edit.duplicate", s.duplicate_enabled.local(), |m| m.duplicate(), None),
            cmd_key("menu.edit.delete", s.delete_enabled.local(), |m| m.delete(), Some("Delete")),
            sep(),
            cmd_key("menu.edit.select_all", s.select_all_enabled.local(), |m| m.select_all(), Some("Ctrl+A")),
            cmd_key("menu.edit.deselect_all", s.deselect_all_enabled.local(), |m| m.deselect_all(), Some("Ctrl+D")),
            cmd_key("menu.edit.invert_selection", s.invert_selection_enabled.local(), |m| m.invert_selection(), Some("Ctrl+Shift+I")),
            cmd_key("menu.edit.group", s.group_enabled.local(), |m| m.group(), Some("Ctrl+Shift+G")),
            cmd_key("menu.edit.ungroup", s.ungroup_enabled.local(), |m| m.ungroup(), Some("Ctrl+Shift+U")),
            sep(),
            cmd_key("menu.edit.bring_to_front", s.bring_to_front_enabled.local(), |m| m.bring_to_front(), Some("Ctrl+Shift+OemCloseBrackets")),
            cmd_key("menu.edit.bring_forward", s.bring_forward_enabled.local(), |m| m.bring_forward(), Some("Ctrl+Shift+F")),
            cmd_key("menu.edit.send_backward", s.send_backward_enabled.local(), |m| m.send_backward(), Some("Ctrl+Shift+B")),
            cmd_key("menu.edit.send_to_back", s.send_to_back_enabled.local(), |m| m.send_to_back(), Some("Ctrl+Shift+OemOpenBrackets")),
            sep(),
            cmd_key("menu.edit.save_quick_style", s.save_quick_style_enabled.local(), |m| m.save_quick_style(), None),
            #[cfg(not(target_os = "macos"))]
            sep(),
            #[cfg(not(target_os = "macos"))]
            item_key("menu.edit.preferences", action("prefs:editor"), Some("Ctrl+OemComma")),
        ],
    )
}

fn image_menu(ctx: &Ctx) -> MenuEntry {
    let s = ctx.sink;
    let scope = ctx.scope.clone();
    let trim_scope = scope.clone();
    let colors = CANVAS_COLORS
        .iter()
        .map(|&(name, hex)| {
            MenuEntry::action_dynamic(
                move || jiffshot_i18n::canvas_color_name(crate::i18n::current(), name),
                act(move || s.canvas_color.set(hex.to_owned())),
                None,
            )
        })
        .collect();
    let effects = MenuEntry::dynamic_key("menu.image.effects", move || s.effects.get(), |names| {
        grouped_effects(names)
            .into_iter()
            .map(|(group, effects)| match effects.as_slice() {
                [one] => {
                    let canonical = one.clone();
                    let label_key = one.clone();
                    MenuEntry::action_dynamic(
                        move || jiffshot_i18n::effect_name(crate::i18n::current(), &label_key),
                        action(format!("effect:{canonical}")),
                        None,
                    )
                }
                _ => {
                    let group_key = group.clone();
                    MenuEntry::submenu_dynamic(
                        move || jiffshot_i18n::effect_group_name(crate::i18n::current(), &group_key),
                        effects
                            .iter()
                            .map(|name| {
                                let canonical = name.clone();
                                let label_key = name.clone();
                                MenuEntry::action_dynamic(
                                    move || jiffshot_i18n::effect_name(crate::i18n::current(), &label_key),
                                    action(format!("effect:{canonical}")),
                                    None,
                                )
                            })
                            .collect(),
                    )
                }
            })
            .collect()
    });
    submenu_key(
        "menu.image",
        vec![
            cmd_key("menu.image.crop", s.tool_crop_menu_enabled.local(), |m| m.tool_crop_menu(), None),
            cmd_key("menu.image.auto_trim", s.auto_trim_enabled.local(), |m| m.auto_trim(), None),
            item_key("menu.image.trim", act(move || ask_trim(&trim_scope, s)), None),
            item_key("menu.image.resize", act(move || ask_resize(&scope, s)), Some("Ctrl+Shift+R")),
            sep(),
            cmd_key("menu.image.rotate_left", s.rotate_left_enabled.local(), |m| m.rotate_left(), None),
            cmd_key("menu.image.rotate_right", s.rotate_right_enabled.local(), |m| m.rotate_right(), None),
            cmd_key("menu.image.flip_horizontal", s.flip_horizontal_enabled.local(), |m| m.flip_horizontal(), None),
            cmd_key("menu.image.flip_vertical", s.flip_vertical_enabled.local(), |m| m.flip_vertical(), None),
            sep(),
            cmd_key("menu.image.resize50", s.resize50_enabled.local(), |m| m.resize50(), None),
            cmd_key("menu.image.resize200", s.resize200_enabled.local(), |m| m.resize200(), None),
            cmd_key("menu.image.expand_canvas", s.expand_canvas_enabled.local(), |m| m.expand_canvas(), None),
            cmd_key("menu.image.flatten_selected", s.flatten_selected_enabled.local(), |m| m.flatten_selected(), Some("Ctrl+T")),
            cmd_key("menu.image.flatten_all", s.flatten_enabled.local(), |m| m.flatten(), Some("Ctrl+Shift+T")),
            cmd_key("menu.image.smart_redact", s.smart_redact_enabled.local(), |m| m.smart_redact(), None),
            sep(),
            cmd_key("menu.image.grab_text", s.grab_text_enabled.local(), |m| m.grab_text(), None),
            cmd_key("menu.image.simplify", s.simplify_enabled.local(), |m| m.simplify(), None),
            sep(),
            submenu_key("menu.image.canvas_color", colors),
            effects,
        ],
    )
}

/// The Share menu: the share destinations, then Copy image, Export and Print.
fn share_menu(ctx: &Ctx) -> MenuEntry {
    let s = ctx.sink;
    MenuEntry::dynamic_key("menu.share", move || s.shares.get(), move |shares| {
        let mut items = share_items(shares);
        items.push(sep());
        items.push(cmd_key("menu.share.copy_image", s.copy_image_enabled.local(), |m| m.copy_image(), None));
        items.push(cmd_key("menu.share.export", s.export_enabled.local(), |m| m.export(), None));
        items.push(cmd_key("menu.share.print", s.print_enabled.local(), |m| m.print(), None));
        items
    })
}

/// Destinations are named after programs ("sublime_text"), not schema
/// headers: their underscores are kept. Built-in destinations are translated.
fn share_items(shares: &[String]) -> Vec<MenuEntry> {
    shares
        .iter()
        .map(|name| {
            let canonical = name.clone();
            let label_key = name.clone();
            MenuEntry::action_dynamic(
                move || jiffshot_i18n::share_name(crate::i18n::current(), &label_key),
                action(format!("share:{canonical}")),
                None,
            )
        })
        .collect()
}

/// Tools: every tool, the first nine on Ctrl+1 … Ctrl+9.
fn tools_menu(ctx: &Ctx) -> MenuEntry {
    let s = ctx.sink;
    let tools: [(&'static str, Signal<bool>, Call); 23] = [
        ("tool.menu.select", s.tool_select_enabled.local(), |m| m.tool_select()),
        ("tool.menu.move", s.tool_move_enabled.local(), |m| m.tool_move()),
        ("tool.menu.arrow", s.tool_arrow_enabled.local(), |m| m.tool_arrow()),
        ("tool.menu.line", s.tool_line_enabled.local(), |m| m.tool_line()),
        ("tool.menu.shape", s.tool_shape_enabled.local(), |m| m.tool_shape()),
        ("tool.menu.text", s.tool_text_enabled.local(), |m| m.tool_text()),
        ("tool.menu.callout", s.tool_callout_enabled.local(), |m| m.tool_callout()),
        ("tool.menu.step", s.tool_step_enabled.local(), |m| m.tool_step()),
        ("tool.menu.pen", s.tool_pen_enabled.local(), |m| m.tool_pen()),
        ("tool.menu.highlight", s.tool_highlight_enabled.local(), |m| m.tool_highlight()),
        ("tool.menu.blur", s.tool_blur_enabled.local(), |m| m.tool_blur()),
        ("tool.menu.magnify", s.tool_magnify_enabled.local(), |m| m.tool_magnify()),
        ("tool.menu.spotlight", s.tool_spotlight_enabled.local(), |m| m.tool_spotlight()),
        ("tool.menu.stamp", s.tool_stamp_enabled.local(), |m| m.tool_stamp()),
        ("tool.menu.fill", s.tool_fill_enabled.local(), |m| m.tool_fill()),
        ("tool.menu.crop", s.tool_crop_enabled.local(), |m| m.tool_crop()),
        ("tool.menu.cut_out", s.tool_cut_out_enabled.local(), |m| m.tool_cut_out()),
        ("tool.menu.selection", s.tool_selection_enabled.local(), |m| m.tool_selection()),
        ("tool.menu.eyedropper", s.tool_eyedropper_enabled.local(), |m| m.tool_eyedropper()),
        ("tool.menu.smart_move", s.tool_smart_move_enabled.local(), |m| m.tool_smart_move()),
        ("tool.menu.text_replace", s.tool_text_replace_enabled.local(), |m| m.tool_text_replace()),
        ("tool.menu.magic_wand", s.tool_magic_wand_enabled.local(), |m| m.tool_magic_wand()),
        ("tool.menu.eraser", s.tool_eraser_enabled.local(), |m| m.tool_eraser()),
    ];
    const GESTURES: [&str; 9] = ["Ctrl+D1", "Ctrl+D2", "Ctrl+D3", "Ctrl+D4", "Ctrl+D5", "Ctrl+D6", "Ctrl+D7", "Ctrl+D8", "Ctrl+D9"];
    let items = tools.into_iter().enumerate().map(|(i, (key, enabled, f))| cmd_key(key, enabled, f, GESTURES.get(i).copied())).collect();
    submenu_key("menu.tools", items)
}

fn view_menu(ctx: &Ctx) -> MenuEntry {
    let s = ctx.sink;
    let grid = Signal::new(ctx.canvas.show_pixel_grid());
    let canvas = ctx.canvas_handle();
    let pixel_grid = item_key(
        "menu.view.pixel_grid",
        act(move || {
            let canvas = canvas.get();
            canvas.set_show_pixel_grid(!canvas.show_pixel_grid());
            grid.set(canvas.show_pixel_grid());
        }),
        Some("Ctrl+G"),
    )
    .checked(grid);
    let theme_key = if cfg!(target_os = "linux") { "menu.view.cycle_theme_linux" } else { "menu.view.cycle_theme" };
    submenu_key(
        "menu.view",
        vec![
            cmd_key("menu.view.zoom_in", s.zoom_in_enabled.local(), |m| m.zoom_in(), Some("Ctrl+OemPlus")),
            cmd_key("menu.view.zoom_out", s.zoom_out_enabled.local(), |m| m.zoom_out(), Some("Ctrl+OemMinus")),
            cmd_key("menu.view.fit", s.zoom_fit_enabled.local(), |m| m.zoom_fit(), Some("Ctrl+Alt+D0")),
            cmd_key("menu.view.actual_size", s.zoom_actual_enabled.local(), |m| m.zoom_actual(), Some("Ctrl+D0")),
            pixel_grid,
            sep(),
            cmd_key("menu.view.library_view", s.toggle_library_view_enabled.local(), |m| m.toggle_library_view(), Some("Ctrl+L")),
            cmd_key("menu.view.show_closed", s.show_closed_enabled.local(), |m| m.show_closed(), None),
            sep(),
            toggle_key("menu.view.side_bar", s.show_side_bar.local()),
            toggle_key("menu.view.effects_panel", s.show_effects.local()),
            toggle_key("menu.view.recent_tray", s.show_tray.local()),
            toggle_key("menu.view.toolbar_labels", s.tool_labels.local()),
            cmd_key("menu.view.reset_toolbar", s.reset_toolbar_enabled.local(), |m| m.reset_toolbar(), None),
            cmd_key(theme_key, s.cycle_theme_enabled.local(), |m| m.cycle_theme(), None),
        ],
    )
}

fn video_menu(ctx: &Ctx) -> MenuEntry {
    let s = ctx.sink;
    submenu_key(
        "menu.video",
        vec![
            cmd_key("menu.video.play_pause", s.play_pause_enabled.local(), |m| m.play_pause(), None),
            cmd_key("menu.video.mark_start", s.set_trim_start_enabled.local(), |m| m.set_trim_start(), None),
            cmd_key("menu.video.mark_end", s.set_trim_end_enabled.local(), |m| m.set_trim_end(), None),
            sep(),
            cmd_key("menu.video.prev_frame", s.prev_frame_enabled.local(), |m| m.prev_frame(), None),
            cmd_key("menu.video.next_frame", s.next_frame_enabled.local(), |m| m.next_frame(), None),
            cmd_key("menu.video.mute", s.toggle_mute_enabled.local(), |m| m.toggle_mute(), None),
            sep(),
            cmd_key("menu.video.export_selection", s.export_video_enabled.local(), |m| m.export_video(), None),
            cmd_key("menu.video.cut_selection", s.cut_selection_enabled.local(), |m| m.cut_selection(), None),
            cmd_key("menu.video.save_edited", s.save_enabled.local(), |m| m.save(), None),
            cmd_key("menu.video.silent_copy", s.silent_copy_enabled.local(), |m| m.silent_copy(), None),
            cmd_key("menu.video.export_gif", s.export_gif_enabled.local(), |m| m.export_gif(), None),
            cmd_key("menu.video.combine_videos", s.combine_videos_enabled.local(), |m| m.combine_videos(), None),
            cmd_key("menu.video.video_from_images", s.video_from_images_enabled.local(), |m| m.video_from_images(), None),
            cmd_key("menu.video.narrated_video", s.narrate_images_enabled.local(), |m| m.narrate_images(), None),
            cmd_key("menu.video.frame_to_image", s.frame_to_image_enabled.local(), |m| m.frame_to_image(), None),
        ],
    )
}

fn help_menu(ctx: &Ctx) -> MenuEntry {
    let shortcuts = ctx.scope.clone();
    #[cfg(not(target_os = "macos"))]
    let about = ctx.scope.clone();
    #[allow(unused_mut)]
    let mut items = vec![
        item_key("menu.help.shortcuts", act(move || with_owner(&shortcuts, dialogs::keyboard_shortcuts)), Some("F1")),
        #[cfg(not(target_os = "macos"))]
        sep(),
    ];
    // The portable build updates itself; installed copies update through
    // their installer.
    #[cfg(windows)]
    if crate::portable_update::is_portable() {
        let updates = ctx.scope.clone();
        items.push(item_key("menu.help.check_updates", act(move || crate::portable_update::check_now(&updates)), None));
    }
    #[cfg(not(target_os = "macos"))]
    items.push(item_key("menu.help.about", act(move || with_owner(&about, dialogs::about)), None));
    submenu_key("menu.help", items)
}

/// Shows a dialog over the editor window.
fn with_owner(scope: &AppScope, show: fn(&AppScope, &Window) -> Result<()>) {
    if let Some(owner) = scope.main_window() {
        #[cfg(target_os = "macos")]
        let result = owner.is_visible().and_then(|visible| {
            if !visible {
                crate::app::with(|app| app.restore_editor_ui());
                if let Some(canvas) = crate::ui::canvas() {
                    canvas.restore();
                }
                owner.show()?;
            }
            show(scope, &owner)
        });
        #[cfg(not(target_os = "macos"))]
        let result = show(scope, &owner);
        if let Err(error) = result {
            eprintln!("could not show the dialog: {error}");
        }
    }
}

/// The image's size, from the document line ("1600 × 1000 px · …").
pub fn document_size(info: &str) -> Option<(u32, u32)> {
    let (w, rest) = info.split_once(" × ")?;
    let h = rest.split(|c: char| !c.is_ascii_digit()).next()?;
    Some((w.trim().rsplit(' ').next()?.parse().ok()?, h.parse().ok()?))
}

/// Image ▸ Resize image.
fn ask_resize(scope: &AppScope, sink: MainViewModelSink) {
    let (Some(owner), Some((w, h))) = (scope.main_window(), document_size(&sink.document_info.get_untracked())) else { return };
    if let Err(error) = dialogs::resize_image(scope, &owner, w, h, |w, h| run(format!("resize:{w},{h}"))) {
        eprintln!("could not show Resize image: {error}");
    }
}

/// Image ▸ Trim.
fn ask_trim(scope: &AppScope, sink: MainViewModelSink) {
    let (Some(owner), Some((w, h))) = (scope.main_window(), document_size(&sink.document_info.get_untracked())) else { return };
    if let Err(error) = dialogs::trim(scope, &owner, w, h, |[l, t, r, b]| run(format!("trim-image:{l},{t},{r},{b}"))) {
        eprintln!("could not show Trim: {error}");
    }
}

// ---- toolbar menus ----------------------------------------------------------

/// Create ▾: an image from a template (with its options), combining
/// captures, and videos made from images.
pub fn create_flyout(ctx: &Ctx) -> El<MenuFlyout> {
    let s = ctx.sink;
    let templates = reactive_items(
        MenuItem::el().header(crate::i18n::text("menu.create.image_from_template")),
        MenuItem::items,
        move || s.templates.get(),
        |names: &Vec<String>| {
            names
                .iter()
                .map(|name| {
                    let canonical = name.clone();
                    let label_key = name.clone();
                    MenuEntry::action_dynamic(
                        move || jiffshot_i18n::template_name(crate::i18n::current(), &label_key),
                        action(format!("template:{canonical}")),
                        None,
                    )
                    .into()
                })
                .collect()
        },
    );
    let themes = reactive_items(
        MenuItem::el().header(crate::i18n::text("menu.create.template_theme")),
        MenuItem::items,
        move || s.template_themes.get(),
        move |names: &Vec<String>| {
            names
                .iter()
                .map(|name| {
                    let (shown, picked, label_key) = (name.clone(), name.clone(), name.clone());
                    MenuItem::el()
                        .header(move || jiffshot_i18n::template_theme_name(crate::i18n::current(), &label_key))
                        .toggle_type(MenuItemToggleType::Radio)
                        .checked(move || s.template_theme.get() == shown)
                        .command(act(move || s.template_theme.set_if_changed(picked.clone())))
                        .into()
                })
                .collect()
        },
    );
    let footer = TextBox::el()
        .width(220.0)
        .placeholder_text(crate::i18n::text("menu.create.footer_placeholder"))
        .text(move || s.template_footer.get())
        .with_op(move |scope, text_box| {
            let reader = text_box.clone();
            text_box.clone().on_lost_focus(scope, move |_| {
                if let Ok(text) = reader.text() {
                    s.template_footer.set_if_changed(text.unwrap_or_default());
                }
            })?;
            Ok(())
        });
    MenuFlyout::el()
        .item(templates)
        .item(themes)
        .item(AnyEl::from(toggle_key("menu.create.captions", s.template_captions.local())))
        .item(AnyEl::from(toggle_key("menu.create.numbers", s.template_numbers.local())))
        .item(
            MenuItem::el()
                .header(crate::i18n::text("menu.create.footer"))
                .item(MenuItem::el().header(footer).stays_open_on_click(true)),
        )
        .item(Separator::el())
        .item(AnyEl::from(cmd_key("menu.create.combine_images", s.combine_images_enabled.local(), |m| m.combine_images(), None)))
        .item(AnyEl::from(cmd_key("library.combine", s.combine_selected_enabled.local(), |m| m.combine_selected(), None)))
        .item(Separator::el())
        .item(AnyEl::from(cmd_key("menu.create.video_from_images", s.video_from_images_enabled.local(), |m| m.video_from_images(), None)))
        .item(AnyEl::from(cmd_key("menu.create.narrated_video", s.narrate_images_enabled.local(), |m| m.narrate_images(), None)))
        .item(AnyEl::from(cmd_key("menu.create.combine_videos", s.combine_videos_enabled.local(), |m| m.combine_videos(), None)))
}

/// Share ▾: the share destinations, Export and Print.
pub fn share_flyout(ctx: &Ctx) -> El<MenuFlyout> {
    let s = ctx.sink;
    reactive_items(MenuFlyout::el(), MenuFlyout::items, move || s.shares.get(), move |shares: &Vec<String>| {
        let mut items = share_items(shares);
        items.push(sep());
        items.push(cmd_key("menu.share.export", s.export_enabled.local(), |m| m.export(), None));
        items.push(cmd_key("menu.share.print", s.print_enabled.local(), |m| m.print(), None));
        items.into_iter().map(AnyEl::from).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::document_size;

    #[test]
    fn the_document_size_comes_from_its_line() {
        assert_eq!(document_size("1600 × 1000 px · 3 objects"), Some((1600, 1000)));
        assert_eq!(document_size(""), None);
    }
}
