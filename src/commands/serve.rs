use crate::cli::{Cli, ServeArgs};
use crate::error::Result;

use super::working_dir;

pub(super) async fn run(cli: &Cli, args: &ServeArgs) -> Result<()> {
    let cwd = working_dir(cli)?;
    mybot_server::serve(mybot_server::ServeOptions {
        cwd,
        model: cli.model.clone(),
        permission: cli.permission_mode()?,
        host: args.host.clone(),
        port: args.port,
        token: args.token.clone(),
        print_token: !args.no_print_token,
    })
    .await
}
