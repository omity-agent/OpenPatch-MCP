use super::{collect_characters, map_characters};
use alloc::borrow::Cow;
use icu_properties::{CodePointSetData, props::DefaultIgnorableCodePoint};
use unicode_normalization::{IsNormalized, UnicodeNormalization as _, is_nfc_quick, is_nfkc_quick};
pub(super) fn canonical_equivalence(source: &str) -> Cow<'_, str> {
    if source.is_ascii() || is_nfc_quick(source.chars()) == IsNormalized::Yes {
        return Cow::Borrowed(source);
    }
    collect_characters(source, source.nfc())
}
pub(super) fn ignore_invisible(source: &str) -> Cow<'_, str> {
    if source.is_ascii() {
        return Cow::Borrowed(source);
    }
    let invisible = CodePointSetData::new::<DefaultIgnorableCodePoint>();
    map_characters(source, |character| {
        (!invisible.contains(character)).then_some(character)
    })
}
pub(super) fn unicode_compatibility(source: &str) -> Cow<'_, str> {
    if source.is_ascii() || is_nfkc_quick(source.chars()) == IsNormalized::Yes {
        return Cow::Borrowed(source);
    }
    collect_characters(source, source.nfkc())
}
pub(super) fn punctuation(source: &str) -> Cow<'_, str> {
    if source.is_ascii() {
        return Cow::Borrowed(source);
    }
    map_characters(source, |character| {
        Some(match character {
            '\u{2010}' | '\u{2011}' | '\u{2012}' | '\u{2013}' | '\u{2014}' | '\u{2015}'
            | '\u{2212}' | '\u{2E3A}' | '\u{2E3B}' => '-',
            '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}' | '\u{2039}' | '\u{203A}'
            | '\u{275B}' | '\u{275C}' => '\'',
            '\u{00AB}' | '\u{00BB}' | '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{201F}'
            | '\u{275D}' | '\u{275E}' | '\u{300C}' | '\u{300D}' | '\u{300E}' | '\u{300F}' => '"',
            '\u{3001}' => ',',
            '\u{3002}' => '.',
            other => other,
        })
    })
}
