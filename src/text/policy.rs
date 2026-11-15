use super::{LineEndings, Sequence};
use clap::{Args, ValueEnum};
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Args)]
pub struct LineEndingOptions {
    #[arg(long = "edit-line-endings", value_enum, default_value_t)]
    pub edit: EditLineEndings,
    #[arg(long = "create-line-endings", value_enum, default_value_t)]
    pub create: CreateLineEndings,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
#[non_exhaustive]
pub enum EditLineEndings {
    #[default]
    Preserve,
    Lf,
    Crlf,
    Original,
}
impl EditLineEndings {
    pub(crate) const fn forced_sequence(self) -> Option<Sequence> {
        match self {
            Self::Lf => Some(Sequence::Lf),
            Self::Crlf => Some(Sequence::CrLf),
            Self::Preserve | Self::Original => None,
        }
    }
    pub(crate) fn render(self, contents: String) -> String {
        match self.forced_sequence() {
            Some(sequence) => render_sequence(contents, sequence),
            None => contents,
        }
    }
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
#[non_exhaustive]
pub enum CreateLineEndings {
    #[default]
    Preserve,
    Lf,
    Crlf,
}
impl CreateLineEndings {
    pub(crate) fn render(self, contents: String) -> String {
        match self {
            Self::Preserve => contents,
            Self::Lf => render_sequence(contents, Sequence::Lf),
            Self::Crlf => render_sequence(contents, Sequence::CrLf),
        }
    }
}
fn render_sequence(contents: String, sequence: Sequence) -> String {
    let normalized = LineEndings::normalize_owned(contents);
    match sequence {
        Sequence::Lf => normalized,
        Sequence::Cr | Sequence::CrLf => normalized.replace('\n', sequence.as_str()),
    }
}
