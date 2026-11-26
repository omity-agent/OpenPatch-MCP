use crate::{
    operation::{INTERNAL_FAILURE, OperationOutput, OperationService},
    service::{
        RuntimeError,
        cli::{Cli, InputStyle},
    },
};
use error_stack::{Report, ResultExt as _};
use rmcp::{
    ErrorData as McpError, ServerHandler,
    handler::server::{
        router::tool::{ToolRoute, ToolRouter},
        tool::{schema_for_input, schema_for_type},
        wrapper::Parameters,
    },
    model::{CallToolResult, ContentBlock, Tool},
    schemars, tool, tool_handler,
};
use serde::Deserialize;
#[derive(Clone)]
pub struct Application {
    tool_router: ToolRouter<Self>,
    service: OperationService,
}
#[derive(Debug, Deserialize, schemars :: JsonSchema)]
pub struct ApplyPatchRequest {
    pub patch: String,
}
#[derive(Debug, Deserialize, schemars :: JsonSchema)]
pub struct ReplaceRequest {
    pub path: String,
    pub old_string: String,
    pub new_string: String,
}
#[derive(Debug, Deserialize, schemars :: JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UndoPatchRequest {
    # [schemars (length (min = 1) , inner (regex (pattern = crate :: operation :: model :: ID_PATTERN)))]
    pub ids: Vec<String>,
}
impl Application {
    #[inline]
    pub fn new(cli: Cli) -> Result<Self, Report<RuntimeError>> {
        Ok(Self {
            tool_router: Self::tool_router(cli.style)?,
            service: OperationService::open_default(cli.line_endings)?,
        })
    }
    #[cfg(test)]
    fn with_database(path: &std::path::Path, cli: Cli) -> Result<Self, Report<RuntimeError>> {
        Ok(Self {
            tool_router: Self::tool_router(cli.style)?,
            service: OperationService::open(path, cli.line_endings)?,
        })
    }
    fn tool_router(style: InputStyle) -> Result<ToolRouter<Self>, Report<RuntimeError>> {
        let mut router =
            ToolRouter::new().with_route((Self::undo_patch_tool_attr(), Self::undo_patch));
        add_apply_route(&mut router, style)?;
        Ok(router)
    }
    fn apply_openai(
        &self,
        Parameters(request): Parameters<ApplyPatchRequest>,
    ) -> Result<CallToolResult, McpError> {
        let output = self.service.apply(&request.patch);
        to_tool_result("apply_patch", &output)
    }
    fn apply_general(
        &self,
        Parameters(request): Parameters<ReplaceRequest>,
    ) -> Result<CallToolResult, McpError> {
        let output = self
            .service
            .replace(&request.path, &request.old_string, &request.new_string);
        to_tool_result("apply_patch", &output)
    }
    # [tool (name = "undo_patch" , description = "When you want to undo changes, always use the `undo_patch` tool instead of manually rewriting them. The tool is more efficient and ensures that the undoed content are exactly the same as the original." , output_schema = rmcp :: handler :: server :: tool :: schema_for_type ::< crate :: operation :: PatchToolOutput > ())]
    async fn undo_patch(
        &self,
        Parameters(request): Parameters<UndoPatchRequest>,
    ) -> Result<CallToolResult, McpError> {
        let output = self.service.undo(&request.ids);
        to_tool_result("undo_patch", &output)
    }
}
fn add_apply_route(
    router: &mut ToolRouter<Application>,
    style: InputStyle,
) -> Result<(), Report<RuntimeError>> {
    match style { InputStyle :: General => router . add_route (ToolRoute :: new (apply_tool :: < ReplaceRequest > ("Replace an exact string in a file." ,) ? , Application :: apply_general ,)) , InputStyle :: Openai => router . add_route (ToolRoute :: new (apply_tool :: < ApplyPatchRequest > ("The `apply_patch` tool can be used to edit files. Only absolute paths are allowed. Each patch is assigned an ID. This is a FREEFORM tool, so do not wrap the patch in JSON." ,) ? , Application :: apply_openai ,)) , }
    Ok(())
}
fn apply_tool<Request>(description: &'static str) -> Result<Tool, Report<RuntimeError>>
where
    Request: schemars::JsonSchema + 'static,
{
    let input_schema = schema_for_input::<Request>().map_err(|error| {
        Report::new(RuntimeError::ToolSchema(error)).attach(core::any::type_name::<Request>())
    })?;
    Ok(Tool::new("apply_patch", description, input_schema)
        .with_raw_output_schema(schema_for_type::<crate::operation::PatchToolOutput>()))
}
fn to_tool_result(tool: &str, output: &OperationOutput) -> Result<CallToolResult, McpError> {
    if let Some(report) = output.runtime_errors() {
        eprintln!("error: {tool}: {report:?}");
        if !output.has_tool_output() {
            return Err(McpError::internal_error(INTERNAL_FAILURE, None));
        }
    }
    encode_tool_result(output).map_err(|report| {
        eprintln!("error: {tool}: {report:?}");
        McpError::internal_error(INTERNAL_FAILURE, None)
    })
}
fn encode_tool_result(output: &OperationOutput) -> Result<CallToolResult, Report<RuntimeError>> {
    let succeeded = output.succeeded();
    let content = vec![ContentBlock::text(output.render())];
    let serialized = output
        .structured()
        .change_context(RuntimeError::ToolResult)
        .attach("serializing the operation output")?;
    let structured_content = rmcp::serde_json::Value::deserialize(&serialized)
        .change_context(RuntimeError::ToolResult)
        .attach("converting structured content to the MCP transport representation")?;
    let mut result = if succeeded {
        CallToolResult::success(content)
    } else {
        CallToolResult::error(content)
    };
    result.structured_content = Some(structured_content);
    Ok(result)
}
# [tool_handler (router = self . tool_router)]
#[expect(
    clippy::unused_async_trait_impl,
    reason = "The rmcp tool_handler macro generates an async list_tools method without await"
)]
impl ServerHandler for Application {}
#[cfg(test)]
#[path = "../../test/service/server.rs"]
mod tests;
