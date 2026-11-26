use error_stack::{Report, ResultExt as _};
use openpatch::service::{RuntimeError, cli::Cli, server::Application};
use rmcp::service::QuitReason;
#[global_allocator]
static ALLOC: snmalloc_rs::SnMalloc = snmalloc_rs::SnMalloc;
#[tokio::main]
async fn main() -> Result<(), Report<RuntimeError>> {
    let cli = <Cli as clap::Parser>::parse();
    let application = Application::new(cli)?;
    let service = rmcp::ServiceExt::serve(application, rmcp::transport::stdio())
        .await
        .change_context(RuntimeError::InitializeTransport)?;
    let reason = service
        .waiting()
        .await
        .change_context(RuntimeError::Transport)?;
    if let QuitReason::JoinError(error) = reason {
        return Err(Report::new(error).change_context(RuntimeError::Transport));
    }
    Ok(())
}
