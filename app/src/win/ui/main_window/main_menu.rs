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

/// Shown in Open recent while the list is empty.
const NO_RECENT_FILES: &str = "(no recent files)";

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

/// A menu header. Headers are text blocks, which do not underline access
/// keys, so the schema's `_` markers are dropped.
fn header(text: &str) -> String {
    text.replace('_', "")
}

/// A menu item that runs `command`, with an optional shortcut.
fn item(text: &str, command: Command, gesture: Option<&str>) -> MenuEntry {
    MenuEntry::action(&header(text), command, gesture)
}

/// A menu item for a view-model command.
fn cmd(text: &str, enabled: Signal<bool>, f: Call, gesture: Option<&str>) -> MenuEntry {
    item(text, command(enabled, f), gesture).enabled(enabled)
}

/// A check item that flips `value` (a writable property).
fn toggle(text: &str, value: Signal<bool>) -> MenuEntry {
    item(text, act(move || value.set(!value.get_untracked())), None).checked(value)
}

/// A submenu.
fn submenu(text: &str, items: Vec<MenuEntry>) -> MenuEntry {
    MenuEntry::Submenu(header(text), items)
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
            item("About Jiffshot", act(move || with_owner(&about, dialogs::about)), None),
            sep(),
            item("Settings…", action("prefs:editor"), Some("Ctrl+OemComma")),
        ],
    )?;
    ctx.scope.set_application_menu(Some(&application))
}

fn file_menu(ctx: &Ctx) -> MenuEntry {
    let s = ctx.sink;
    submenu(
        "_File",
        vec![
            cmd("New _capture", s.new_capture_enabled.local(), |m| m.new_capture(), Some("Ctrl+Shift+N")),
            cmd("Capture _window…", s.open_capture_window_enabled.local(), |m| m.open_capture_window(), None),
            cmd("_Record video", s.record_video_enabled.local(), |m| m.record_video(), None),
            cmd("_New image", s.new_image_enabled.local(), |m| m.new_image(), Some("Ctrl+N")),
            cmd("New from clip_board", s.new_from_clipboard_enabled.local(), |m| m.new_from_clipboard(), Some("Ctrl+Shift+V")),
            cmd("_Open…", s.open_enabled.local(), |m| m.open(), Some("Ctrl+O")),
            open_recent(s),
            cmd("Co_mbine images…", s.combine_images_enabled.local(), |m| m.combine_images(), None),
            sep(),
            cmd("_Save", s.save_enabled.local(), |m| m.save(), Some("Ctrl+S")),
            cmd("Save _as…", s.save_as_enabled.local(), |m| m.save_as(), Some("Ctrl+Shift+S")),
            cmd("_Export image…", s.export_enabled.local(), |m| m.export(), Some("Ctrl+E")),
            cmd("Copy _image", s.copy_image_enabled.local(), |m| m.copy_image(), Some("Ctrl+Shift+C")),
            cmd("_Print…", s.print_enabled.local(), |m| m.print(), Some("Ctrl+P")),
            cmd("D_uplicate file", s.duplicate_file_enabled.local(), |m| m.duplicate_file(), Some("Ctrl+Shift+D")),
            cmd("_Close", s.close_file_enabled.local(), |m| m.close_file(), Some("Ctrl+W")),
            cmd("Delete _file", s.delete_file_enabled.local(), |m| m.delete_file(), Some("Ctrl+Delete")),
            sep(),
            cmd("Open _library folder", s.open_library_folder_enabled.local(), |m| m.open_library_folder(), None),
            #[cfg(not(target_os = "macos"))]
            cmd("E_xit", s.exit_enabled.local(), |m| m.exit(), Some("Ctrl+Q")),
        ],
    )
}

/// File ▸ Open recent: the recent files by name, newest first.
fn open_recent(sink: MainViewModelSink) -> MenuEntry {
    let enabled = sink.open_recent_file_enabled;
    MenuEntry::dynamic("Open _recent", move || sink.recent_files.get(), move |files| {
        if files.is_empty() {
            return vec![MenuEntry::Disabled(NO_RECENT_FILES.to_owned())];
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
    submenu(
        "_Edit",
        vec![
            cmd("_Undo", s.undo_enabled.local(), |m| m.undo(), Some("Ctrl+Z")),
            cmd("_Redo", s.redo_enabled.local(), |m| m.redo(), Some("Ctrl+Y")),
            sep(),
            cmd("Cu_t", s.cut_enabled.local(), |m| m.cut(), Some("Ctrl+X")),
            cmd("_Copy", s.copy_enabled.local(), |m| m.copy(), Some("Ctrl+C")),
            cmd("_Paste", s.paste_enabled.local(), |m| m.paste(), Some("Ctrl+V")),
            cmd("_Duplicate", s.duplicate_enabled.local(), |m| m.duplicate(), None),
            cmd("De_lete", s.delete_enabled.local(), |m| m.delete(), Some("Delete")),
            sep(),
            cmd("Select _all", s.select_all_enabled.local(), |m| m.select_all(), Some("Ctrl+A")),
            cmd("Dese_lect all", s.deselect_all_enabled.local(), |m| m.deselect_all(), Some("Ctrl+D")),
            cmd("_Invert selection", s.invert_selection_enabled.local(), |m| m.invert_selection(), Some("Ctrl+Shift+I")),
            cmd("_Group", s.group_enabled.local(), |m| m.group(), Some("Ctrl+Shift+G")),
            cmd("U_ngroup", s.ungroup_enabled.local(), |m| m.ungroup(), Some("Ctrl+Shift+U")),
            sep(),
            cmd("Bring to _front", s.bring_to_front_enabled.local(), |m| m.bring_to_front(), Some("Ctrl+Shift+OemCloseBrackets")),
            cmd("Bring _forward", s.bring_forward_enabled.local(), |m| m.bring_forward(), Some("Ctrl+Shift+F")),
            cmd("Send _backward", s.send_backward_enabled.local(), |m| m.send_backward(), Some("Ctrl+Shift+B")),
            cmd("Send to bac_k", s.send_to_back_enabled.local(), |m| m.send_to_back(), Some("Ctrl+Shift+OemOpenBrackets")),
            sep(),
            cmd("Save as _quick style", s.save_quick_style_enabled.local(), |m| m.save_quick_style(), None),
            #[cfg(not(target_os = "macos"))]
            sep(),
            #[cfg(not(target_os = "macos"))]
            item("_Preferences…", action("prefs:editor"), Some("Ctrl+OemComma")),
        ],
    )
}

fn image_menu(ctx: &Ctx) -> MenuEntry {
    let s = ctx.sink;
    let scope = ctx.scope.clone();
    let trim_scope = scope.clone();
    let colors = CANVAS_COLORS
        .iter()
        .map(|&(name, hex)| item(name, act(move || s.canvas_color.set(hex.to_owned())), None))
        .collect();
    let effects = MenuEntry::dynamic("_Effects", move || s.effects.get(), |names| {
        grouped_effects(names)
            .into_iter()
            .map(|(group, effects)| match effects.as_slice() {
                [one] => item(one, action(format!("effect:{one}")), None),
                _ => submenu(&group, effects.iter().map(|name| item(name, action(format!("effect:{name}")), None)).collect()),
            })
            .collect()
    });
    submenu(
        "_Image",
        vec![
            cmd("_Crop", s.tool_crop_menu_enabled.local(), |m| m.tool_crop_menu(), None),
            cmd("_Auto trim", s.auto_trim_enabled.local(), |m| m.auto_trim(), None),
            item("_Trim…", act(move || ask_trim(&trim_scope, s)), None),
            item("Resize _image…", act(move || ask_resize(&scope, s)), Some("Ctrl+Shift+R")),
            sep(),
            cmd("Rotate _left", s.rotate_left_enabled.local(), |m| m.rotate_left(), None),
            cmd("Rotate _right", s.rotate_right_enabled.local(), |m| m.rotate_right(), None),
            cmd("Flip _horizontal", s.flip_horizontal_enabled.local(), |m| m.flip_horizontal(), None),
            cmd("Flip _vertical", s.flip_vertical_enabled.local(), |m| m.flip_vertical(), None),
            sep(),
            cmd("Resize to _50%", s.resize50_enabled.local(), |m| m.resize50(), None),
            cmd("Resize to _200%", s.resize200_enabled.local(), |m| m.resize200(), None),
            cmd("E_xpand canvas to fit objects", s.expand_canvas_enabled.local(), |m| m.expand_canvas(), None),
            cmd("_Flatten selected", s.flatten_selected_enabled.local(), |m| m.flatten_selected(), Some("Ctrl+T")),
            cmd("Flatten a_ll", s.flatten_enabled.local(), |m| m.flatten(), Some("Ctrl+Shift+T")),
            cmd("Smart _redact", s.smart_redact_enabled.local(), |m| m.smart_redact(), None),
            sep(),
            cmd("_Grab text", s.grab_text_enabled.local(), |m| m.grab_text(), None),
            cmd("_Simplify", s.simplify_enabled.local(), |m| m.simplify(), None),
            sep(),
            submenu("Canvas c_olor", colors),
            effects,
        ],
    )
}

/// The Share menu: the share destinations, then Copy image, Export and Print.
fn share_menu(ctx: &Ctx) -> MenuEntry {
    let s = ctx.sink;
    MenuEntry::dynamic("_Share", move || s.shares.get(), move |shares| {
        let mut items = share_items(shares);
        items.push(sep());
        items.push(cmd("Copy image", s.copy_image_enabled.local(), |m| m.copy_image(), None));
        items.push(cmd("Export…", s.export_enabled.local(), |m| m.export(), None));
        items.push(cmd("Print…", s.print_enabled.local(), |m| m.print(), None));
        items
    })
}

/// Destinations are named after programs ("sublime_text"), not schema
/// headers: their underscores are kept.
fn share_items(shares: &[String]) -> Vec<MenuEntry> {
    shares.iter().map(|name| MenuEntry::action(name, action(format!("share:{name}")), None)).collect()
}

/// Tools: every tool, the first nine on Ctrl+1 … Ctrl+9.
fn tools_menu(ctx: &Ctx) -> MenuEntry {
    let s = ctx.sink;
    let tools: [(&str, Signal<bool>, Call); 23] = [
        ("Select _region", s.tool_select_enabled.local(), |m| m.tool_select()),
        ("_Move", s.tool_move_enabled.local(), |m| m.tool_move()),
        ("_Arrow", s.tool_arrow_enabled.local(), |m| m.tool_arrow()),
        ("_Line", s.tool_line_enabled.local(), |m| m.tool_line()),
        ("_Shape", s.tool_shape_enabled.local(), |m| m.tool_shape()),
        ("_Text", s.tool_text_enabled.local(), |m| m.tool_text()),
        ("_Callout", s.tool_callout_enabled.local(), |m| m.tool_callout()),
        ("S_tep", s.tool_step_enabled.local(), |m| m.tool_step()),
        ("_Pen", s.tool_pen_enabled.local(), |m| m.tool_pen()),
        ("_Highlight", s.tool_highlight_enabled.local(), |m| m.tool_highlight()),
        ("_Blur", s.tool_blur_enabled.local(), |m| m.tool_blur()),
        ("_Magnify", s.tool_magnify_enabled.local(), |m| m.tool_magnify()),
        ("Spotlig_ht", s.tool_spotlight_enabled.local(), |m| m.tool_spotlight()),
        ("Stam_p", s.tool_stamp_enabled.local(), |m| m.tool_stamp()),
        ("_Fill", s.tool_fill_enabled.local(), |m| m.tool_fill()),
        ("_Crop", s.tool_crop_enabled.local(), |m| m.tool_crop()),
        ("Cut _Out", s.tool_cut_out_enabled.local(), |m| m.tool_cut_out()),
        ("Se_lection", s.tool_selection_enabled.local(), |m| m.tool_selection()),
        ("_Eyedropper", s.tool_eyedropper_enabled.local(), |m| m.tool_eyedropper()),
        ("Smart _Move", s.tool_smart_move_enabled.local(), |m| m.tool_smart_move()),
        ("Text _Replace", s.tool_text_replace_enabled.local(), |m| m.tool_text_replace()),
        ("Magic _Wand", s.tool_magic_wand_enabled.local(), |m| m.tool_magic_wand()),
        ("Era_ser", s.tool_eraser_enabled.local(), |m| m.tool_eraser()),
    ];
    const GESTURES: [&str; 9] = ["Ctrl+D1", "Ctrl+D2", "Ctrl+D3", "Ctrl+D4", "Ctrl+D5", "Ctrl+D6", "Ctrl+D7", "Ctrl+D8", "Ctrl+D9"];
    let items = tools.into_iter().enumerate().map(|(i, (text, enabled, f))| cmd(text, enabled, f, GESTURES.get(i).copied())).collect();
    submenu("_Tools", items)
}

fn view_menu(ctx: &Ctx) -> MenuEntry {
    let s = ctx.sink;
    let grid = Signal::new(ctx.canvas.show_pixel_grid());
    let canvas = ctx.canvas_handle();
    let pixel_grid = item(
        "Pixel _grid",
        act(move || {
            let canvas = canvas.get();
            canvas.set_show_pixel_grid(!canvas.show_pixel_grid());
            grid.set(canvas.show_pixel_grid());
        }),
        Some("Ctrl+G"),
    ).checked(grid);
    submenu(
        "_View",
        vec![
            cmd("Zoom _in", s.zoom_in_enabled.local(), |m| m.zoom_in(), Some("Ctrl+OemPlus")),
            cmd("Zoom _out", s.zoom_out_enabled.local(), |m| m.zoom_out(), Some("Ctrl+OemMinus")),
            cmd("_Fit", s.zoom_fit_enabled.local(), |m| m.zoom_fit(), Some("Ctrl+Alt+D0")),
            cmd("_Actual size", s.zoom_actual_enabled.local(), |m| m.zoom_actual(), Some("Ctrl+D0")),
            pixel_grid,
            sep(),
            cmd("_Library view", s.toggle_library_view_enabled.local(), |m| m.toggle_library_view(), Some("Ctrl+L")),
            cmd("Show captures _closed from the tray", s.show_closed_enabled.local(), |m| m.show_closed(), None),
            sep(),
            toggle("Side _bar", s.show_side_bar.local()),
            toggle("_Effects panel", s.show_effects.local()),
            toggle("Recent captures _tray", s.show_tray.local()),
            toggle("Toolbar labe_ls", s.tool_labels.local()),
            cmd("Show _all tools in their usual order", s.reset_toolbar_enabled.local(), |m| m.reset_toolbar(), None),
            cmd(crate::desktop_theme::menu_cycle_label(), s.cycle_theme_enabled.local(), |m| m.cycle_theme(), None),
        ],
    )
}

fn video_menu(ctx: &Ctx) -> MenuEntry {
    let s = ctx.sink;
    submenu(
        "Vi_deo",
        vec![
            cmd("_Play / pause", s.play_pause_enabled.local(), |m| m.play_pause(), None),
            cmd("Mark selection _start", s.set_trim_start_enabled.local(), |m| m.set_trim_start(), None),
            cmd("Mark selection _end", s.set_trim_end_enabled.local(), |m| m.set_trim_end(), None),
            sep(),
            cmd("P_revious frame", s.prev_frame_enabled.local(), |m| m.prev_frame(), None),
            cmd("_Next frame", s.next_frame_enabled.local(), |m| m.next_frame(), None),
            cmd("_Mute", s.toggle_mute_enabled.local(), |m| m.toggle_mute(), None),
            sep(),
            cmd("Save _selection as MP4…", s.export_video_enabled.local(), |m| m.export_video(), None),
            cmd("_Cut selection", s.cut_selection_enabled.local(), |m| m.cut_selection(), None),
            cmd("Save edited _video", s.save_enabled.local(), |m| m.save(), None),
            cmd("Save a si_lent copy…", s.silent_copy_enabled.local(), |m| m.silent_copy(), None),
            cmd("Export _GIF…", s.export_gif_enabled.local(), |m| m.export_gif(), None),
            cmd("C_ombine videos…", s.combine_videos_enabled.local(), |m| m.combine_videos(), None),
            cmd("Video from _images…", s.video_from_images_enabled.local(), |m| m.video_from_images(), None),
            cmd("Narrated video from images…", s.narrate_images_enabled.local(), |m| m.narrate_images(), None),
            cmd("Edit _frame as image", s.frame_to_image_enabled.local(), |m| m.frame_to_image(), None),
        ],
    )
}

fn help_menu(ctx: &Ctx) -> MenuEntry {
    let shortcuts = ctx.scope.clone();
    #[cfg(not(target_os = "macos"))]
    let about = ctx.scope.clone();
    submenu(
        "_Help",
        vec![
            item("_Keyboard shortcuts", act(move || with_owner(&shortcuts, dialogs::keyboard_shortcuts)), Some("F1")),
            #[cfg(not(target_os = "macos"))]
            sep(),
            #[cfg(not(target_os = "macos"))]
            item("_About Jiffshot", act(move || with_owner(&about, dialogs::about)), None),
        ],
    )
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
    let templates = reactive_items(MenuItem::el().header("Image from template"), MenuItem::items, move || s.templates.get(), |names: &Vec<String>| {
        names.iter().map(|name| item(name, action(format!("template:{name}")), None).into()).collect()
    });
    let themes = reactive_items(MenuItem::el().header("Template theme"), MenuItem::items, move || s.template_themes.get(), move |names: &Vec<String>| {
        names
            .iter()
            .map(|name| {
                let (shown, picked) = (name.clone(), name.clone());
                MenuItem::el()
                    .header(name.clone())
                    .toggle_type(MenuItemToggleType::Radio)
                    .checked(move || s.template_theme.get() == shown)
                    .command(act(move || s.template_theme.set_if_changed(picked.clone())))
                    .into()
            })
            .collect()
    });
    let footer = TextBox::el()
        .width(220.0)
        .placeholder_text("Footer text (optional)")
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
        .item(AnyEl::from(toggle("Captions under images", s.template_captions.local())))
        .item(AnyEl::from(toggle("Number images", s.template_numbers.local())))
        .item(MenuItem::el().header("Footer").item(MenuItem::el().header(footer).stays_open_on_click(true)))
        .item(Separator::el())
        .item(AnyEl::from(cmd("Combine images…", s.combine_images_enabled.local(), |m| m.combine_images(), None)))
        .item(AnyEl::from(cmd("Combine the picked captures", s.combine_selected_enabled.local(), |m| m.combine_selected(), None)))
        .item(Separator::el())
        .item(AnyEl::from(cmd("Video from images…", s.video_from_images_enabled.local(), |m| m.video_from_images(), None)))
        .item(AnyEl::from(cmd("Narrated video from images…", s.narrate_images_enabled.local(), |m| m.narrate_images(), None)))
        .item(AnyEl::from(cmd("Combine videos…", s.combine_videos_enabled.local(), |m| m.combine_videos(), None)))
}

/// Share ▾: the share destinations, Export and Print.
pub fn share_flyout(ctx: &Ctx) -> El<MenuFlyout> {
    let s = ctx.sink;
    reactive_items(MenuFlyout::el(), MenuFlyout::items, move || s.shares.get(), move |shares: &Vec<String>| {
        let mut items = share_items(shares);
        items.push(sep());
        items.push(cmd("Export…", s.export_enabled.local(), |m| m.export(), None));
        items.push(cmd("Print…", s.print_enabled.local(), |m| m.print(), None));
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
