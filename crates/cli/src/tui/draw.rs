fn draw(
    tui: &mut Tui,
    input: Option<Input>,
    app: &mut App,
    run_command: &RunCommandFn,
    output_drain: &OutputDrainFn,
    groups: &[MenuGroup],
) {
    let ctx = &mut tui.create_context(input);

    // 滚轮归属：只有鼠标悬停在候选浮层内时才滚动候选；悬停在聊天输出区则
    // 翻聊天记录。弹窗打开时聊天记录不响应滚轮。
    // 框架约定：`y < 0` 向上滚（高亮上移），`y > 0` 向下滚（高亮下移）。
    let wheel = ctx.scroll_delta();
    let hovering_suggestions = !app.completions.is_empty() && ctx.hover_in_classname("suggestions");
    if app.dialog.is_none() && hovering_suggestions {
        if wheel.y < 0 {
            app.cycle_completion(-1);
            ctx.set_input_consumed();
        } else if wheel.y > 0 {
            app.cycle_completion(1);
            ctx.set_input_consumed();
        }
    } else if app.dialog.is_none() && !ctx.hover_in_classname("sidebar") {
        // 悬停在侧栏时把滚轮让给侧栏自己的 scrollarea（E.17），别抢去翻聊天记录。
        if wheel.y < 0 {
            app.scroll_up((-wheel.y) as usize);
            ctx.set_input_consumed();
        } else if wheel.y > 0 {
            app.scroll_down(wheel.y as usize);
            ctx.set_input_consumed();
        }
    }

    // 对齐 upstream microsoft/edit：菜单栏、主体、输入栏、状态栏作为 root 下
    // 纵向堆叠的三段，不套外层边框；弹窗 / 浮层在其后叠加。
    draw_menubar(ctx, app, run_command, output_drain, groups);
    draw_body(ctx, app);
    draw_input(ctx, app, run_command, output_drain);
    if app.show_statusbar() {
        draw_status(ctx, app);
    }
    draw_dialog(ctx, app, run_command, output_drain);
    if let Some(argv) = app.pending_side_cmd.take() {
        run_argv(app, run_command, output_drain, &argv, false, false);
    }

    if let Some(key) = ctx.keyboard_input() {
        if key == kbmod::CTRL | vk::Q {
            app.exit = true;
            ctx.set_input_consumed();
        } else if key == kbmod::CTRL | vk::C {
            // 仅中断正在运行的后台命令；无命令运行时不退出（退出仍走 Ctrl+Q）。
            if app.interrupt_command() {
                ctx.set_input_consumed();
            }
        } else if app.dialog.is_none() && key == vk::PRIOR {
            // PgUp：聊天记录向上回看一页。
            let page = (ctx.size().height - 3).max(1).max(0) as usize;
            app.scroll_up(page);
            ctx.set_input_consumed();
        } else if app.dialog.is_none() && key == vk::NEXT {
            // PgDn：聊天记录向下翻一页，回到底部恢复跟随。
            let page = (ctx.size().height - 3).max(1).max(0) as usize;
            app.scroll_down(page);
            ctx.set_input_consumed();
        }
    }
}

/// Whether a menu entry is currently shown.
///
/// Mutually exclusive visibility entries (#174) hide the entry that would be a
/// no-op: "hide sidebar" disappears while the sidebar is already hidden, and so
/// on. Shared by the TUI menu bar and the GUI menu bar so both agree.
pub(crate) fn menu_item_visible(
    action: &Action,
    show_sidebar: bool,
    show_statusbar: bool,
    show_notification: bool,
) -> bool {
    let Action::Run(argv) = action else { return true };
    let cmd = argv.join(" ");
    match cmd.as_str() {
        "ui component remove sidebar" => show_sidebar,
        "ui component add sidebar" => !show_sidebar,
        "ui component remove statusbar" => show_statusbar,
        "ui component add statusbar" => !show_statusbar,
        "ui component remove notification" => show_notification,
        "ui component add notification" => !show_notification,
        _ => true,
    }
}

/// The status bar line: every registered bottom fragment joined with ` | `.
pub(crate) fn status_text(fragments: &[String]) -> String {
    fragments.join(" | ")
}

fn draw_menubar(
    ctx: &mut Context,
    app: &mut App,
    run_command: &RunCommandFn,
    output_drain: &OutputDrainFn,
    groups: &[MenuGroup],
) {
    ctx.menubar_begin();
    ctx.attr_background_rgba(app.menubar_bg);
    ctx.attr_foreground_rgba(app.menubar_fg);
    // 菜单栏撑满整行宽度，与下方主体 / 输入框 / 状态栏左右边缘对齐。
    ctx.attr_intrinsic_size(Size { width: COORD_TYPE_SAFE_MAX, height: 1 });
    let contains_focus = ctx.contains_focus();
    for group in groups {
        if ctx.menubar_menu_begin(group.name.as_str(), group.accel) {
            for item in &group.items {
                // Mutually exclusive visibility entries (#174) are filtered by the
                // current visibility state; the rule itself lives in
                // `menu_item_visible` so the GUI menu bar applies it identically.
                if !menu_item_visible(
                    &item.action,
                    app.show_sidebar(),
                    app.show_statusbar(),
                    app.show_notification(),
                ) {
                    continue;
                }
                let clicked = ctx.menubar_menu_button(item.label.as_str(), '\0', vk::NULL);
                if clicked {
                    run_action(app, run_command, output_drain, &item.action);
                }
            }
            ctx.menubar_menu_end();
        }
    }
    if !contains_focus && ctx.consume_shortcut(vk::F10) {
        ctx.steal_focus();
    }
    ctx.menubar_end();
}

/// 计算聊天记录滚动起始行偏移。
///
/// 框架 scrollarea 以 `scroll_offset.y` 定位：`0` 为最早一行，`base`（总行数
/// 减视口高度）为贴最新一行。回看历史时 `scroll_y` 增大，偏移从底部向顶部
/// 回退，并在顶部钳制到 0。
fn chat_offset(total: usize, view: usize, follow: bool, scroll_y: usize) -> usize {
    let base = total.saturating_sub(view);
    if follow { base } else { base.saturating_sub(scroll_y) }
}

fn draw_body(ctx: &mut Context, app: &mut App) {
    // 内部纵向：菜单栏(1) + 主体 + 输入框(1) + 状态栏(1)。
    let show_sidebar = app.show_sidebar();
    if !show_sidebar {
        // Keep the registered sidebar state intact in App for later restore.
    }
    let reserved = if app.show_statusbar() { 3 } else { 2 };
    let body_height = (ctx.size().height - reserved).max(1);

    let show_notification = app.show_notification() && app.notification_open;
    ctx.table_begin("body");
    let mut columns: Vec<isize> = Vec::new();
    if show_notification {
        // The table's last `SAFE_MAX` column stretches to fill; compute explicit
        // widths when a fixed right-hand bar is present (#206).
        let screen = ctx.size().width;
        let left_w = if show_sidebar { 26 } else { 0 };
        if show_sidebar {
            columns.push(26);
        }
        columns.push((screen - left_w - 34).max(1));
        columns.push(34);
    } else if show_sidebar {
        columns.push(26);
        columns.push(COORD_TYPE_SAFE_MAX);
    } else {
        columns.push(COORD_TYPE_SAFE_MAX);
    }
    ctx.table_set_columns(&columns);
    ctx.attr_intrinsic_size(Size { width: COORD_TYPE_SAFE_MAX, height: body_height });
    ctx.table_next_row();

    if show_sidebar {
        // 左侧：会话 / 成员。整个侧栏共用一个滚动区，栏目各自可折叠。
        ctx.block_begin("sidebar");
        ctx.attr_padding(Rect::two(0, 1));
        ctx.attr_intrinsic_size(Size { width: 26, height: body_height });

        ctx.scrollarea_begin("sidebar-scroll", Size { width: 26, height: body_height });

        draw_sidebar_registry(ctx, app);

        ctx.scrollarea_end();
        ctx.block_end();
    }

    // 右侧：聊天记录滚动区。全量喂入，由框架 scrollarea 处理滚轮 / 滚动条 /
    // 翻页；`follow` 时贴底，否则按回看行数上移。
    let total = app.log.len();
    let view = body_height.max(0) as usize;
    let off = chat_offset(total, view, app.follow, app.scroll_y);

    ctx.scrollarea_begin("chat", Size { width: COORD_TYPE_SAFE_MAX, height: body_height });
    // 与侧栏共用左右各 1 格内边距：聊天文字不贴双栏分界，左右对称
    // （滚动条仍由框架在最右列自动预留）。
    ctx.attr_padding(Rect::two(0, 1));
    // 必须在加入子节点之前定位滚动偏移：begin 返回时 last_node 仍是挂
    // ScrollareaContent 的外层容器；进入子节点后 last_node 会变成叶子节点，
    // 再调用 scrollarea_scroll_to 会命中框架的 debug_assert!(false)。
    ctx.scrollarea_scroll_to(Point { x: 0, y: off as CoordType });
    for (i, text) in app.view_components.iter().enumerate() {
        ctx.next_block_id_mixin(100_000 + i as u64);
        ctx.styled_label_begin("view-component");
        ctx.styled_label_set_foreground(ctx.indexed(LineKind::System.color()));
        ctx.styled_label_add_text(text);
        ctx.styled_label_end();
    }
    for (i, line) in app.log.iter().enumerate() {
        ctx.next_block_id_mixin(i as u64);
        ctx.styled_label_begin("log-line");
        ctx.styled_label_set_foreground(ctx.indexed(line.kind.color()));
        ctx.styled_label_add_text(&line.text);
        ctx.styled_label_end();
    }
    ctx.scrollarea_end();

    if show_notification {
        draw_notification_bar(ctx, app, body_height);
    }

    ctx.table_end();
}

/// Right-side notification bar (#206): scrollable stack entries; each entry has
/// an `X` remove control on the left, renders at most 3 lines when collapsed
/// with an ellipsis, toggles expansion on single click, and opens the full text
/// on double click.
fn draw_notification_bar(ctx: &mut Context, app: &mut App, body_height: isize) {
    let entries = app.notifications.clone();
    let bw = app.menubar_bg;
    let fg = app.menubar_fg;
    ctx.block_begin("notification-bar");
    ctx.attr_intrinsic_size(Size { width: 34, height: body_height });
    ctx.attr_padding(Rect::two(0, 1));
    ctx.scrollarea_begin("notification-scroll", Size { width: 34, height: body_height });
    if entries.is_empty() {
        ctx.label("notification-none", &format!("  {}", crate::tr("tui.none")));
    }
    for (i, n) in entries.iter().enumerate() {
        ctx.next_block_id_mixin(i as u64);
        ctx.styled_label_begin("notification-remove");
        ctx.attr_background_rgba(bw);
        ctx.attr_foreground_rgba(fg);
        ctx.styled_label_add_text("X");
        let remove = ctx.mouse_click_activated();
        ctx.styled_label_end();
        if remove {
            app.remove_notification_by_id(&n.id);
        }
        let (lines, truncated) = crate::notifications::preview_lines(&n.text, n.expanded, 30);
        ctx.next_block_id_mixin(10_000 + i as u64);
        ctx.list_begin("notification-message");
        let mut action: Option<(bool, bool)> = None;
        for line in &lines {
            match ctx.list_item(false, line) {
                ListSelection::Activated => action = Some((false, true)),
                ListSelection::Selected => action = Some((true, false)),
                ListSelection::Unchanged => {}
            }
        }
        ctx.list_end();
        if let Some((single, double)) = action {
            if double {
                app.open_notification_full(&n.text);
            } else if single && truncated {
                app.toggle_notification_by_id(&n.id);
            }
        }
    }
    ctx.scrollarea_end();
    ctx.block_end();
}

/// 注册表驱动侧栏：遍历插件登记的栏目壳，按 `source` 取宿主快照，模板回填条目外观。
fn draw_sidebar_registry(ctx: &mut Context, app: &mut App) {
    let sections = app.side_sections.clone();
    for (i, section) in sections.iter().enumerate() {
        let open = *app.side_open.get(&section.id).unwrap_or(&section.default_open);
        let glyph = if open { "#" } else { ">" };
        let title = if section.source == "views" {
            crate::tr("sidebar.view").to_string()
        } else {
            section.title.clone()
        };
        ctx.next_block_id_mixin(i as u64);
        let clicked = ctx.row_button(
            "sidebar-reg-section",
            &section_header_text(&title, glyph),
            app.menubar_bg,
            app.menubar_fg,
        );
        let open = if clicked { !open } else { open };
        app.side_open.insert(section.id.clone(), open);
        if !open {
            continue;
        }
        let templates: Vec<ui_registry::RegSideItem> =
            app.side_items.iter().filter(|item| item.section == section.id).cloned().collect();
        match section.source.as_str() {
            "sessions" => render_sessions_template(ctx, app, &templates),
            "members" => render_members_template(ctx, app, &templates),
            "plugins" => render_plugins_template(ctx, app, &templates),
            "views" => render_views_list(ctx, app),
            _ => {
                ctx.label("none", &format!("  {}", crate::tr("tui.none")));
            }
        }
    }
}

/// 固定 `View` 侧栏段：只列未移除的 View；当前项前带居中圆点；单击/双击直接切换。
fn render_views_list(ctx: &mut Context, app: &mut App) {
    let active: Vec<ui_registry::RegView> =
        app.views.iter().filter(|v| !v.removed).cloned().collect();
    if active.is_empty() {
        ctx.label("views-none", &format!("  {}", crate::tr("tui.none")));
        return;
    }
    ctx.list_begin("sidebar-views");
    for v in &active {
        let marker = if v.current { "·" } else { " " };
        let text = format!("{marker} {}", v.display_title());
        match ctx.list_item(false, &text) {
            // Single click puts the switch command into the prompt; double
            // click executes it immediately.
            ListSelection::Selected => {
                if app.dialog.is_none() {
                    // Like every other sidebar list: single click inserts the
                    // registered text fragment (the View name), never executes.
                    app.input = format!("{} ", v.name);
                    app.refocus_input = true;
                }
            }
            ListSelection::Activated => {
                app.pending_side_cmd = Some(vec![
                    "ui".to_string(),
                    "view".to_string(),
                    "switch".to_string(),
                    v.name.clone(),
                ]);
            }
            ListSelection::Unchanged => {}
        }
    }
    ctx.list_end();
}

/// 回填模板占位：`{name}` ↔ 条目名，`{namespace}` ↔ 命名空间；未声明占位原样保留。
pub(crate) fn fill_side_label(label: &str, name: &str, namespace: &str) -> String {
    label.replace("{name}", name).replace("{namespace}", namespace)
}

/// 按主 / 次行与高亮标记选取模板；高亮无匹配时回退到该行任意模板。
pub(crate) fn find_template(
    templates: &[ui_registry::RegSideItem],
    line: i32,
    highlight: bool,
) -> Option<&ui_registry::RegSideItem> {
    templates
        .iter()
        .find(|t| t.line == line && t.highlight == highlight)
        .or_else(|| templates.iter().find(|t| t.line == line))
}

/// 会话快照：当前会话套用高亮模板整行绿色；其余按普通模板缩进列出。
fn render_sessions_template(
    ctx: &mut Context,
    app: &mut App,
    templates: &[ui_registry::RegSideItem],
) {
    if app.sessions.is_empty() {
        let freq =
            app.current_freq.clone().unwrap_or_else(|| crate::tr("tui.not_joined").to_string());
        ctx.label("freq", &format!("  {freq}"));
        return;
    }
    ctx.list_begin("sidebar-sessions");
    let sessions = app.sessions.clone();
    for s in &sessions {
        let name = s.name.clone();
        let tpl = find_template(templates, 0, s.current);
        let (prefix, text, highlight) = match tpl {
            Some(t) => {
                (t.prefix.clone(), fill_side_label(&t.label, &name, ""), t.highlight && s.current)
            }
            None => ("  ".to_string(), name.clone(), s.current),
        };
        let sel = if highlight {
            ctx.styled_list_item_begin();
            ctx.styled_label_set_foreground(ctx.indexed(IndexedColor::Green));
            ctx.styled_label_add_text(&format!("{prefix}{text}"));
            ctx.styled_list_item_end(false)
        } else {
            ctx.list_item(false, &format!("{prefix}{text}"))
        };
        match sel {
            ListSelection::Selected => app.handle_side_action(tpl, &name, "", false),
            ListSelection::Activated => app.handle_side_action(tpl, &name, "", true),
            ListSelection::Unchanged => {}
        }
    }
    ctx.list_end();
}

/// 成员快照：按成员模板回填条目名；空快照显示 `(none)`。
fn render_members_template(
    ctx: &mut Context,
    app: &mut App,
    templates: &[ui_registry::RegSideItem],
) {
    if app.members.is_empty() {
        ctx.label("none", &format!("  {}", crate::tr("tui.none")));
        return;
    }
    ctx.list_begin("sidebar-members");
    let members = app.members.clone();
    for m in &members {
        let name = m.clone();
        let tpl = find_template(templates, 0, false).cloned();
        let text = match &tpl {
            Some(t) => format!("{}{}", t.prefix, fill_side_label(&t.label, &name, "")),
            None => format!("  {name}"),
        };
        let sel = ctx.list_item(false, &text);
        match sel {
            ListSelection::Selected => app.handle_side_action(tpl.as_ref(), &name, "", false),
            ListSelection::Activated => app.handle_side_action(tpl.as_ref(), &name, "", true),
            ListSelection::Unchanged => {}
        }
    }
    ctx.list_end();
}

/// 插件快照：主行插件名，次行命令命名空间；双击分别插入对应名字。
fn render_plugins_template(
    ctx: &mut Context,
    app: &mut App,
    templates: &[ui_registry::RegSideItem],
) {
    if app.plugins.is_empty() {
        ctx.label("plugin-none", &format!("  {}", crate::tr("tui.none")));
        return;
    }
    ctx.list_begin("sidebar-plugins");
    let plugins = app.plugins.clone();
    for p in &plugins {
        let name = p.name.clone();
        let ns = p.namespace.clone();
        let ns_label = if p.active { format!("{ns}*") } else { ns.clone() };
        let tpl0 = find_template(templates, 0, false).cloned();
        let primary = match &tpl0 {
            Some(t) => format!("{}{}", t.prefix, fill_side_label(&t.label, &name, "")),
            None => format!("  • {name}"),
        };
        let sel = ctx.list_item(false, &primary);
        match sel {
            ListSelection::Selected => app.handle_side_action(tpl0.as_ref(), &name, "", false),
            ListSelection::Activated => app.handle_side_action(tpl0.as_ref(), &name, "", true),
            ListSelection::Unchanged => {}
        }

        let tpl1 = find_template(templates, 1, false).cloned();
        let secondary = match &tpl1 {
            Some(t) => format!("{}{}", t.prefix, fill_side_label(&t.label, "", &ns_label)),
            None => format!("  : {ns_label}"),
        };
        let sel2 = ctx.list_item(false, &secondary);
        match sel2 {
            ListSelection::Selected => app.handle_side_action(tpl1.as_ref(), "", &ns, false),
            ListSelection::Activated => app.handle_side_action(tpl1.as_ref(), "", &ns, true),
            ListSelection::Unchanged => {}
        }
    }
    ctx.list_end();
}

/// Action selected by the input-bar arrow keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InputAction {
    /// Move the completion highlight up.
    CompletionPrev,
    /// Move the completion highlight down.
    CompletionNext,
    /// Recall the older history entry.
    HistoryPrev,
    /// Move toward the newest history entry.
    HistoryNext,
    /// The shortcut is not an arrow navigation.
    None,
}

/// Split the arrow-key routes: Up/Down drive the completion list, Shift+Up/Down
/// drive history. The two routes never fall back to each other; an Up/Down with
/// no completions resolves to [`InputAction::None`].
fn resolve_input_action(key: InputKey, has_completions: bool) -> InputAction {
    let shift_up = kbmod::SHIFT | vk::UP;
    let shift_down = kbmod::SHIFT | vk::DOWN;
    match key {
        k if k == vk::UP => {
            if has_completions {
                InputAction::CompletionPrev
            } else {
                InputAction::None
            }
        }
        k if k == vk::DOWN => {
            if has_completions {
                InputAction::CompletionNext
            } else {
                InputAction::None
            }
        }
        k if k == shift_up => InputAction::HistoryPrev,
        k if k == shift_down => InputAction::HistoryNext,
        _ => InputAction::None,
    }
}

fn draw_input(
    ctx: &mut Context,
    app: &mut App,
    run_command: &RunCommandFn,
    output_drain: &OutputDrainFn,
) {
    ctx.table_begin("input-bar");
    ctx.attr_intrinsic_size(Size { width: COORD_TYPE_SAFE_MAX, height: 1 });
    // 与侧栏 / 状态栏共用左右各 1 格内边距，提示符与下方状态栏左缘对齐。
    ctx.attr_padding(Rect::two(0, 1));
    ctx.table_next_row();
    ctx.label("prompt", ">");

    ctx.editline("cmd", &mut app.input);
    ctx.attr_intrinsic_size(Size { width: COORD_TYPE_SAFE_MAX, height: 1 });
    // 首帧把焦点交给输入框；之后不抢，菜单展开时焦点留在菜单。
    ctx.focus_on_first_present();
    // 鼠标点选候选后，焦点曾被候选项抢走；这里交回输入框行容器。
    // 弹窗打开时该标志留给弹窗渲染段，交回弹窗当前字段输入框。
    if app.dialog.is_none() && app.refocus_input {
        app.refocus_input = false;
        ctx.steal_focus();
    }

    // 依据当前输入刷新补全候选。
    app.refresh_completions();

    // 按键判断必须放在候选浮层挂载之前：浮层 list 会被表格包成第二个
    // 兄弟行，list_end 后 last_node 停在浮层行，而焦点在含输入框的兄弟行，
    // 此时再判断子树归属会失配导致 Enter 不触发提交。当前节点仍是包含
    // 输入框的行容器，用 contains_focus 判断子树是否聚焦。
    if ctx.contains_focus() {
        // Up/Down navigate the completion list only; history walks are bound to
        // Shift+Up/Down. The two routes no longer fall back to each other.
        if let Some(key) = ctx.keyboard_input() {
            match resolve_input_action(key, !app.completions.is_empty()) {
                InputAction::CompletionPrev => {
                    app.cycle_completion(-1);
                    ctx.set_input_consumed();
                }
                InputAction::CompletionNext => {
                    app.cycle_completion(1);
                    ctx.set_input_consumed();
                }
                InputAction::HistoryPrev => {
                    app.history_prev();
                    ctx.set_input_consumed();
                }
                InputAction::HistoryNext => {
                    app.history_next();
                    ctx.set_input_consumed();
                }
                InputAction::None => {
                    // Plain arrow keys with no completion stay a no-op but are
                    // consumed so they do not leak to other focus handlers.
                    if key == vk::UP || key == vk::DOWN {
                        ctx.set_input_consumed();
                    }
                }
            }
        }
        if ctx.consume_shortcut(vk::TAB) {
            if !app.completions.is_empty() {
                // Tab 直接接受当前高亮候选并填入输入框。
                app.accept_completion();
            }
        } else if ctx.consume_shortcut(vk::ESCAPE) {
            app.completion_active = false;
        } else if ctx.consume_shortcut(vk::RETURN) {
            if app.completion_active && !app.completions.is_empty() {
                app.accept_completion();
            } else {
                submit(app, run_command, output_drain);
            }
        }
    }

    // 候选非空时叠加补全浮层；弹窗打开时由 `draw_dialog` 负责弹窗内浮层，
    // 主输入框不再重复绘制一份。
    if app.dialog.is_none() {
        draw_suggestions(ctx, app);
    }

    ctx.table_end();
}

/// 候选非空时，在当前控件下方叠加一个浮层列表（对齐 upstream edit 的
/// autocomplete suggestions 浮层），当前高亮项随 `comp_idx` 标记。
fn draw_suggestions(ctx: &mut Context, app: &mut App) {
    if app.completions.is_empty() {
        return;
    }
    let bg = ctx.indexed_alpha(IndexedColor::Background, 3, 4);
    let fg = ctx.contrasted(bg);
    ctx.list_begin("suggestions");
    ctx.attr_float(FloatSpec {
        anchor: Anchor::Last,
        gravity_x: 0.0,
        gravity_y: 1.0,
        offset_x: 0.0,
        offset_y: 0.0,
    });
    ctx.attr_border();
    ctx.attr_background_rgba(bg);
    ctx.attr_foreground_rgba(fg);
    let cands = app.completions.clone();
    let n = cands.len();
    let view = COMPLETION_VIEW.min(n);
    let start = app.comp_scroll.min(n.saturating_sub(view));
    let end = (start + view).min(n);
    for (local, cand) in cands[start..end].iter().enumerate() {
        let idx = start + local;
        let selected = app.completion_active && idx == app.comp_idx;
        let sel = ctx.list_item(selected, cand);
        match sel {
            ListSelection::Activated => {
                app.comp_idx = idx;
                app.accept_completion();
            }
            ListSelection::Selected => {
                app.comp_idx = idx;
                app.completion_active = true;
            }
            ListSelection::Unchanged => {}
        }
    }
    app.clamp_completion_scroll();
    ctx.list_end();
}

/// 底部状态栏：整行文本由插件底部回调按当前状态生成。行内时间戳可点：点一下
/// 在可读时间与原始秒数之间切换（`clock` 命令写 `TIMESTAMP` 选项，#210）。
fn draw_status(ctx: &mut Context, app: &mut App) {
    let left = status_text(&app.bottom_fragments);
    let show_notification = app.show_notification();
    let badge = if show_notification {
        crate::notifications::badge(app.notifications.len())
    } else {
        String::new()
    };
    let total = (ctx.size().width as usize).saturating_sub(2);
    let left_w = display_width(&left);
    let badge_w = display_width(&badge);
    let mid_avail = total.saturating_sub(left_w + badge_w);
    let dyn_line = if show_notification {
        crate::notifications::dynamic_status_line(
            &app.dynamic_notifications,
            mid_avail,
            app.notification_frame,
        )
    } else {
        String::new()
    };
    let dyn_w = crate::notifications::text_width(&dyn_line);
    // Always pad between the left fragment and the `N` badge so the badge
    // stays pinned to the right edge even when no dynamic entries exist.
    let left = crate::notifications::ellipsize(
        &left,
        total.saturating_sub(badge_w + dyn_w),
    );
    let left_w = crate::notifications::text_width(&left);
    let pad = total.saturating_sub(left_w + badge_w + dyn_w);
    let (before, after) = if dyn_w == 0 {
        (pad, 0)
    } else {
        let before = pad / 2;
        (before, pad - before)
    };
    let combined = format!("{left}{}{dyn_line}{}{badge}", " ".repeat(before), " ".repeat(after));

    ctx.table_begin("status");
    ctx.attr_focus_well();
    ctx.attr_background_rgba(app.menubar_bg);
    ctx.attr_foreground_rgba(app.menubar_fg);
    ctx.attr_intrinsic_size(Size { width: COORD_TYPE_SAFE_MAX, height: 1 });
    ctx.attr_padding(Rect::two(0, 1));
    ctx.table_set_columns(&[COORD_TYPE_SAFE_MAX]);
    ctx.table_next_row();
    // 命中区就是整行。这里不能用 `ctx.button`：可聚焦按钮会在首帧抢走输入框
    // 焦点，键入的字符就落到状态栏上（#210）。右端 N 徽标的命中区按鼠标 x 坐标
    // 与徽标宽度判定：#206。
    ctx.styled_label_begin("status");
    ctx.styled_label_add_text(&combined);
    let mouse = ctx.mouse_down_position();
    let clicked = ctx.mouse_click_activated();
    ctx.styled_label_end();
    ctx.table_end();
    if clicked {
        let badge_left = (ctx.size().width - 1 - badge_w as isize).max(0);
        if show_notification && mouse.x >= badge_left {
            app.toggle_notification_open();
        } else {
            // 走统一投递口（本帧末尾派发），与侧栏双击同一条通路。
            app.pending_side_cmd = Some(vec!["clock".to_string(), "toggle".to_string()]);
        }
    }
}

