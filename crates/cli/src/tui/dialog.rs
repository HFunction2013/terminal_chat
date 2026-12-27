fn draw_dialog(
    ctx: &mut Context,
    app: &mut App,
    run_command: &RunCommandFn,
    output_drain: &OutputDrainFn,
) {
    if app.dialog.is_none() {
        return;
    }

    // 内置信息展示弹窗：纯文本 + Close，无文本输入。
    if let Dialog::Info { title, lines } = app.dialog.as_ref().unwrap() {
        ctx.modal_begin("info-dialog", title);
        ctx.block_begin("content");
        ctx.inherit_focus();
        ctx.attr_padding(Rect::three(1, 2, 1));

        // 内容逐行平铺展示，不进滚动区；同一父节点下每行 classname 相同，
        // 用 `next_block_id_mixin` 区分节点 ID。
        for (i, line) in lines.iter().enumerate() {
            ctx.next_block_id_mixin(i as u64);
            ctx.label("info-line", line);
        }

        let closed = ctx.button("info-close", crate::tr("dialog.close"), ButtonStyle::default());
        ctx.block_end();
        if closed {
            app.dialog = None;
        }
        let esc = ctx.modal_end();
        if esc {
            app.dialog = None;
        }
        return;
    }

    // 危险操作确认框：纯按钮，无文本输入。
    if let Dialog::Confirm { message, .. } = app.dialog.as_ref().unwrap() {
        ctx.modal_begin("confirm-dialog", crate::tr("dialog.confirm"));
        ctx.block_begin("content");
        ctx.inherit_focus();
        ctx.attr_padding(Rect::three(1, 2, 1));
        ctx.label("confirm-msg", message);
        ctx.label("confirm-hint", crate::tr("dialog.confirm_hint"));
        let confirmed = ctx.button(
            "confirm-ok",
            crate::tr("dialog.confirm"),
            ButtonStyle::default().bracketed(false),
        );
        ctx.block_end();
        if confirmed {
            dialog_advance(app, run_command, output_drain);
        }
        let esc = ctx.modal_end();
        if esc {
            app.dialog = None;
        }
        return;
    }

    // 统一多字段命令表单：所有字段在同一个带标题弹窗内同时显示，
    // focus 只决定当前可编辑/接受补全的字段。
    let fields: Vec<(String, bool, bool)> = match app.dialog.as_ref().unwrap() {
        Dialog::Form(form) => form
            .spec
            .fields
            .iter()
            .map(|f| {
                (
                    f.label.clone(),
                    f.secret,
                    // PREFER_EXTERNAL_EDITOR 开启时保持单行观感，关闭时才用多行框。
                    f.kind == FieldKind::Multiline && !app.external_editor,
                )
            })
            .collect(),
        Dialog::Confirm { .. } => unreachable!("confirm dialog rendered above"),
        Dialog::Info { .. } => unreachable!("info dialog rendered above"),
    };
    let title = match app.dialog.as_ref().unwrap() {
        Dialog::Form(form) => form.spec.title.clone(),
        _ => unreachable!(),
    };

    ctx.modal_begin("form-dialog", &title);
    ctx.block_begin("content");
    ctx.inherit_focus();
    ctx.attr_padding(Rect::three(1, 2, 1));

    let mut actual_focus: Option<usize> = None;
    for (i, (label, secret, multiline)) in fields.iter().enumerate() {
        ctx.next_block_id_mixin(i as u64 + 1);
        ctx.block_begin("dlg-field");
        ctx.label("dlg-prompt", label);
        let (desired_focus, want_refocus) = match app.dialog.as_ref() {
            Some(Dialog::Form(form)) => (form.focus, app.refocus_input),
            _ => (0, false),
        };
        if let Some(Dialog::Form(form)) = app.dialog.as_mut() {
            let buf = &mut form.values[i];
            if *multiline {
                // 多行字段：Enter 换行，Ctrl+Enter 进入下一字段 / 提交（#209 D.3）。
                ctx.editline_multiline("dlg-input", buf);
            } else if *secret {
                ctx.editline_password("dlg-input", buf);
            } else {
                ctx.editline("dlg-input", buf);
            }
        }
        if i == desired_focus && want_refocus {
            app.refocus_input = false;
            ctx.steal_focus();
        }
        if ctx.contains_focus() {
            actual_focus = Some(i);
        }
        ctx.block_end();
    }
    if let Some(i) = actual_focus {
        if let Some(Dialog::Form(form)) = app.dialog.as_mut() {
            if form.focus != i {
                form.focus = i;
                app.completion_active = false;
                app.comp_idx = 0;
                app.comp_scroll = 0;
            }
        }
    }
    let focus = match app.dialog.as_ref() {
        Some(Dialog::Form(form)) => form.focus,
        _ => 0,
    };
    let focused = ctx.contains_focus();
    app.refresh_completions();
    let mut advance = false;
    let mut move_delta: Option<isize> = None;
    if focused {
        let multiline = fields.get(focus).map(|f| f.2).unwrap_or(false);
        if multiline {
            if ctx.consume_shortcut(kbmod::CTRL | vk::RETURN) {
                advance = true;
            } else if ctx.consume_shortcut(kbmod::SHIFT | vk::TAB) {
                move_delta = Some(-1);
            } else if ctx.consume_shortcut(vk::TAB) {
                move_delta = Some(1);
            }
        } else {
            if ctx.consume_shortcut(kbmod::SHIFT | vk::TAB) {
                move_delta = Some(-1);
            } else if ctx.consume_shortcut(vk::UP) {
                app.cycle_completion(-1);
            } else if ctx.consume_shortcut(vk::DOWN) {
                app.cycle_completion(1);
            } else if ctx.consume_shortcut(vk::TAB) {
                if !app.completions.is_empty() {
                    app.accept_completion();
                } else {
                    move_delta = Some(1);
                }
            } else if ctx.consume_shortcut(vk::RETURN) {
                advance = true;
            }
        }
    }
    ctx.block_end();

    draw_suggestions(ctx, app);

    if let Some(delta) = move_delta {
        form_move_focus(app, delta);
    } else if advance {
        dialog_advance(app, run_command, output_drain);
    }
    let esc = ctx.modal_end();
    if esc {
        app.dialog = None;
    }
}
