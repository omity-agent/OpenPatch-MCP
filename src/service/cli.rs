use crate::text::policy::LineEndingOptions;
use clap::{Parser, ValueEnum};
#[derive(Debug, Clone, Copy, Parser)]
#[command(version, about = "MCP server that applies and records file edits")]
pub struct Cli {
    #[arg(long, value_enum, default_value_t)]
    pub style: InputStyle,
    #[command(flatten)]
    pub line_endings: LineEndingOptions,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
#[non_exhaustive]
pub enum InputStyle {
    #[default]
    General,
    Openai,
}
