#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;
use std::sync::Arc;

pub trait CommandExecutor {
    fn name(&self) -> &'static str;

    fn run(&self, matches: &ArgMatches) -> Result<()>;
}
pub mod background;
pub mod ban;
pub mod call;
pub mod cancel;
pub mod cd;
pub mod checksum;
pub mod clock;
pub mod connect;
pub mod cp;
pub mod create;
pub mod create_freq;
pub mod delete;
pub mod deop;
pub mod disband;
pub mod disconnect;
pub mod download;
pub mod edit;
pub mod editor;
pub mod feedback;
pub mod file_info;
pub mod foreground;
pub mod freq_info;
pub mod get;
pub mod getg;
pub mod ignore;
pub mod join_freq;
pub mod kick;
pub mod lcd;
pub mod leave_freq;
pub mod lls;
pub mod load;
pub mod log;
pub mod lpwd;
pub mod ls;
pub mod mkdir;
pub mod mksource;
pub mod msg;
pub mod mute;
pub mod mv;
pub mod namespace;
pub mod notifications;
pub mod op;
pub mod ping;
pub mod plugin;
pub mod proxy;
pub mod pwd;
pub mod reconnect;
pub mod remote_edit;
pub mod reply;
pub mod restart;
pub mod rm;
pub mod route;
pub mod run;
pub mod schedule;
pub mod schedule_msg;
pub mod sessions;
pub mod set;
pub mod setg;
pub mod shell;
pub mod show;
pub mod sleep;
pub mod source;
pub mod status;
pub mod tasks;
pub mod tcpm;
pub mod tree;
pub mod trop;
#[cfg(feature = "enable-tui")]
pub mod ui;
pub mod unban;
pub mod unignore;
pub mod unload;
pub mod unmute;
pub mod unset;
pub mod unsetg;
pub mod upload;
pub mod user_info;
pub mod view;
pub mod whoami;
pub mod workspace;

pub fn all_commands() -> Vec<Arc<dyn CommandExecutor>> {
    vec![
        Arc::new(setg::SetgCommand),
        Arc::new(clock::ClockCommand),
        Arc::new(get::GetCommand),
        Arc::new(getg::GetgCommand),
        Arc::new(set::SetCommand),
        Arc::new(route::RouteCommand),
        Arc::new(proxy::ProxyCommand),
        Arc::new(show::ShowCommand),
        Arc::new(join_freq::JoinFreqCommand),
        Arc::new(create_freq::CreateFreqCommand),
        Arc::new(background::BackgroundCommand),
        Arc::new(sessions::SessionsCommand),
        Arc::new(load::LoadCommand),
        Arc::new(unload::UnloadCommand),
        Arc::new(plugin::PluginCommand),
        Arc::new(namespace::NamespaceCommand),
        Arc::new(tcpm::TcpmCommand),
        Arc::new(upload::UploadCommand),
        Arc::new(download::DownloadCommand),
        Arc::new(checksum::ChecksumCommand),
        Arc::new(cd::CdCommand),
        Arc::new(pwd::PwdCommand),
        Arc::new(source::SourceCommand),
        Arc::new(mksource::MksourceCommand),
        Arc::new(ls::LsCommand),
        Arc::new(mkdir::MkdirCommand),
        Arc::new(file_info::FileInfoCommand),
        Arc::new(rm::RmCommand),
        Arc::new(mv::MvCommand),
        Arc::new(cp::CpCommand),
        Arc::new(tree::TreeCommand),
        Arc::new(leave_freq::LeaveFreqCommand),
        Arc::new(call::CallCommand),
        Arc::new(msg::MsgCommand),
        Arc::new(schedule_msg::ScheduleMsgCommand),
        Arc::new(cancel::CancelCommand),
        Arc::new(schedule::ScheduleCommand),
        Arc::new(tasks::TasksCommand),
        Arc::new(whoami::WhoamiCommand),
        Arc::new(unset::UnsetCommand),
        Arc::new(unsetg::UnsetgCommand),
        Arc::new(create::CreateCommand),
        Arc::new(run::RunCommand),
        Arc::new(shell::ShellCommand),
        Arc::new(delete::DeleteCommand),
        Arc::new(status::StatusCommand),
        Arc::new(freq_info::FreqInfoCommand),
        Arc::new(reply::ReplyCommand),
        Arc::new(ignore::IgnoreCommand),
        Arc::new(unignore::UnignoreCommand),
        Arc::new(user_info::UserInfoCommand),
        Arc::new(ping::PingCommand),
        Arc::new(foreground::ForegroundCommand),
        Arc::new(disconnect::DisconnectCommand),
        Arc::new(reconnect::ReconnectCommand),
        Arc::new(restart::RestartCommand),
        Arc::new(connect::ConnectCommand),
        Arc::new(log::LogCommand),
        Arc::new(kick::KickCommand),
        Arc::new(lcd::LcdCommand),
        Arc::new(lls::LlsCommand),
        Arc::new(lpwd::LpwdCommand),
        Arc::new(ban::BanCommand),
        Arc::new(unban::UnbanCommand),
        Arc::new(mute::MuteCommand),
        Arc::new(unmute::UnmuteCommand),
        Arc::new(op::OpCommand),
        Arc::new(deop::DeopCommand),
        Arc::new(trop::TropCommand),
        Arc::new(disband::DisbandCommand),
        Arc::new(sleep::SleepCommand),
        Arc::new(editor::EditorCommand),
        Arc::new(edit::EditCommand),
        Arc::new(view::ViewCommand),
        Arc::new(notifications::NotificationsCommand),
        Arc::new(workspace::WorkspaceCommand),
        Arc::new(feedback::FeedbackCommand),
        #[cfg(feature = "enable-tui")]
        Arc::new(ui::UiCommand),
    ]
}

pub fn dispatch(matches: &ArgMatches) -> Result<()> {
    for cmd in all_commands() {
        if let Some(sub_matches) = matches.subcommand_matches(cmd.name()) {
            return cmd.run(sub_matches);
        }
    }
    eprintln!("No matching command found. Use --help for usage information.");
    Ok(())
}

/// 旧版顶层命令被直接调用时打印一条弃用提示，指向替代命令。
///
/// 新分组命令（`plugin load` / `namespace load` 等）直接转发到共享 `execute`，
/// 不经过旧命令的 `run` 入口，因此不会触发此提示。
pub(crate) fn emit_deprecated(legacy: &str, replacement: &str) {
    let Some(lib) = crate::LIB.get() else {
        return;
    };
    cli_core_macros::load_core_symbols!(lib, print_content);
    let msg = crate::tr("std.prompt.cmd.deprecated")
        .replace("{legacy}", legacy)
        .replace("{replacement}", replacement);
    print_content(&msg.into());
}
