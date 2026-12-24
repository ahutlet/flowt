//! Starts `flowt lsp`, which knows everything about Flowt.

use zed_extension_api::settings::LspSettings;
use zed_extension_api::{self as zed, Command, LanguageServerId, Result, Worktree};

struct Flowt;

impl zed::Extension for Flowt {
    fn new() -> Flowt {
        Flowt
    }

    fn language_server_command(
        &mut self,
        server: &LanguageServerId,
        worktree: &Worktree,
    ) -> Result<Command> {
        let settings = LspSettings::for_worktree(server.as_ref(), worktree);
        let path = settings.ok().and_then(|settings| settings.binary?.path);
        let command = path.or_else(|| worktree.which("flowt")).ok_or(
            "Flowt isn't installed, or your terminal doesn't find it. See https://ahutlet.github.io/flowt/start/install",
        )?;
        Ok(Command {
            command,
            args: vec!["lsp".into()],
            env: worktree.shell_env(),
        })
    }
}

zed::register_extension!(Flowt);
