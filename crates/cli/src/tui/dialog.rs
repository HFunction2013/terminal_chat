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

    // 连接配置：服务器与用户名合并在同一个带标题表单中展示；仅当前阶段字段可编辑。
    if matches!(app.dialog, Some(Dialog::Connect { .. })) {
        let (stage, mut server, mut username) = match app.dialog.take().unwrap() {
            Dialog::Connect { stage, server, username } => (stage, server, username),
            other => {
                app.dialog = Some(other);
                unreachable!()
            }
        };
        let title = crate::tr("dialog.connect");
        ctx.modal_begin("connect-dialog", title);
        ctx.block_begin("content");
        ctx.inherit_focus();
        ctx.attr_padding(Rect::three(1, 2, 1));
        let server_label = crate::tr("dialog.connect_server");
        ctx.label("dlg-server-label", server_label);
        let mut advance = false;
        if stage == DialogStage::AskServer {
            ctx.editline("dlg-server-input", &mut server);
            ctx.focus_on_first_present();
            if app.refocus_input {
                app.refocus_input = false;
                ctx.steal_focus();
            }
            advance = ctx.is_focused() && ctx.consume_shortcut(vk::RETURN);
        } else {
            ctx.label("dlg-server-value", server.as_str());
        }
        let user_label = crate::tr("dialog.nickname");
        ctx.label("dlg-user-label", user_label);
        if stage == DialogStage::AskUser {
            ctx.editline("dlg-user-input", &mut username);
            ctx.focus_on_first_present();
            if app.refocus_input {
                app.refocus_input = false;
                ctx.steal_focus();
            }
            advance = ctx.is_focused() && ctx.consume_shortcut(vk::RETURN);
        } else {
            ctx.label("dlg-user-value", username.as_str());
        }
        ctx.block_end();
        app.dialog = Some(Dialog::Connect { stage, server, username });
        if advance {
            dialog_advance(app, run_command, output_drain);
        }
        let esc = ctx.modal_end();
        if esc {
            app.dialog = None;
        }
        return;
    }

    let (title, prompt, secret, multiline) = match app.dialog.as_ref().unwrap() {
        Dialog::Connect { stage, .. } => match stage {
            DialogStage::AskServer => {
                (crate::tr("dialog.connect"), crate::tr("dialog.connect_server"), false, false)
            }
            DialogStage::AskUser => {
                (crate::tr("dialog.nickname"), crate::tr("dialog.nickname"), false, false)
            }
        },
        Dialog::Form(form) => {
            let field = &form.spec.fields[form.focus];
            (
                form.spec.title.as_str(),
                field.label.as_str(),
                field.secret,
                // PREFER_EXTERNAL_EDITOR 开启时保持旧观感（单行输入），关闭时才用多行框。
                field.kind == FieldKind::Multiline && !app.external_editor,
            )
        }
        Dialog::Confirm { .. } => unreachable!("confirm dialog rendered above"),
        Dialog::Info { .. } => unreachable!("info dialog rendered above"),
    };

    ctx.modal_begin("connect-dialog", title);
    ctx.block_begin("content");
    ctx.inherit_focus();
    ctx.attr_padding(Rect::three(1, 2, 1));

    ctx.label("dlg-prompt", prompt);

    let advance = match app.dialog_buffer() {
        Some(buf) => {
            if multiline {
                // 多行字段：Enter 换行，Ctrl+Enter 进入下一步 / 提交（#209 D.3）。
                ctx.editline_multiline("dlg-input", buf);
            } else if secret {
                ctx.editline_password("dlg-input", buf);
            } else {
                ctx.editline("dlg-input", buf);
            }
            ctx.focus_on_first_present();
            // 弹窗内接受补全后，焦点曾被候选浮层抢走；这里交回当前字段输入框。
            if app.refocus_input {
                app.refocus_input = false;
                ctx.steal_focus();
            }
            let focused = ctx.is_focused();
            app.refresh_completions();
            if multiline {
                focused && ctx.consume_shortcut(kbmod::CTRL | vk::RETURN)
            } else {
                if focused {
                    if ctx.consume_shortcut(vk::UP) {
                        app.cycle_completion(-1);
                    } else if ctx.consume_shortcut(vk::DOWN) {
                        app.cycle_completion(1);
                    } else if ctx.consume_shortcut(vk::TAB) {
                        if !app.completions.is_empty() {
                            app.accept_completion();
                        }
                    }
                }
                focused && ctx.consume_shortcut(vk::RETURN)
            }
        }
        None => false,
    };
    ctx.block_end();

    draw_suggestions(ctx, app);

    if advance {
        dialog_advance(app, run_command, output_drain);
    }
    let esc = ctx.modal_end();
    if esc {
        app.dialog = None;
    }
}
