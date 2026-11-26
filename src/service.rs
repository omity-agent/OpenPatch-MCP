pub mod cli;
pub(crate) mod operation;
pub mod server;
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum RuntimeError {
    #[error("failed to open operation history")]
    OpenHistory,
    #[error("failed to acquire the operation lock")]
    Lock,
    #[error("failed to read pending operation history")]
    ReadRecovery,
    #[error("forward recovery blocked; durable intent is retained")]
    Recover,
    #[error("failed to finalize recovered operation history")]
    FinishRecovery,
    #[error("could not start apply_patch batch")]
    ApplyBatch,
    #[error("could not start undo_patch batch")]
    UndoBatch,
    #[error("failed to plan a consistent operation batch")]
    Plan,
    #[error("failed to prepare durable operation history")]
    Prepare,
    #[error("failed to publish files; durable intent is retained for forward recovery")]
    Publish,
    #[error(
        "failed to finalize operation history; durable intent is retained for forward recovery"
    )]
    Finalize,
    #[error("failed to load operation history for undo")]
    LoadUndo,
    #[error("failed to order undo operations")]
    OrderUndo,
    #[error("failed to get the process working directory")]
    WorkingDirectory,
    #[error("failed to expand patch path in this environment")]
    ExpandPath,
    #[error("{0}")]
    File(&'static str),
    #[error("{0}")]
    Invariant(&'static str),
    #[error("failed to generate MCP tool input schema: {0}")]
    ToolSchema(String),
    #[error("failed to serialize the MCP tool result")]
    ToolResult,
    #[error("failed to initialize the MCP transport")]
    InitializeTransport,
    #[error("MCP transport task failed")]
    Transport,
}
