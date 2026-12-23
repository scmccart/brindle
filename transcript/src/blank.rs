//! Which characters draw nothing a person can see, or turn the text round
//! them (OpenSpec change `agents-permission-command`, decision 3): the one
//! rule for what a permission request writes out.

/// Whether `c` draws blank, draws nothing, or only changes how others are
/// drawn: a character of the Unicode properties `White_Space`,
/// `Default_Ignorable_Code_Point` or `Bidi_Control`, of the categories `Cc`
/// or `Cf`, or the braille blank, which is a symbol with no dots. An
/// ordinary space, tab, and line break are among them.
pub fn draws_blank(c: char) -> bool {
    // `is_whitespace` is `White_Space` and `is_control` is `Cc`; the table
    // is the rest, checked over every code point by the test below.
    c.is_whitespace()
        || c.is_control()
        || matches!(
            c,
            '\u{ad}'
                | '\u{34f}'
                | '\u{600}'..='\u{605}'
                | '\u{61c}'
                | '\u{6dd}'
                | '\u{70f}'
                | '\u{890}'..='\u{891}'
                | '\u{8e2}'
                | '\u{115f}'..='\u{1160}'
                | '\u{17b4}'..='\u{17b5}'
                | '\u{180b}'..='\u{180f}'
                | '\u{200b}'..='\u{200f}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{2800}'
                | '\u{3164}'
                | '\u{fe00}'..='\u{fe0f}'
                | '\u{feff}'
                | '\u{ffa0}'
                | '\u{fff0}'..='\u{fffb}'
                | '\u{110bd}'
                | '\u{110cd}'
                | '\u{13430}'..='\u{1343f}'
                | '\u{1bca0}'..='\u{1bca3}'
                | '\u{1d173}'..='\u{1d17a}'
                | '\u{e0000}'..='\u{e0fff}'
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every code point, against the Unicode tables of the `regex` crate
    /// and the characters that draw blank without the properties.
    #[test]
    fn the_table_is_the_unicode_properties_and_the_blanks() {
        let listed = regex::Regex::new(
            r"^[\p{White_Space}\p{Default_Ignorable_Code_Point}\p{Bidi_Control}\p{Cc}\p{Cf}\u{2800}\u{3164}\u{FFA0}\u{115F}\u{1160}]$",
        )
        .expect("the properties");
        let mut buffer = [0u8; 4];
        let wrong: Vec<String> = ('\0'..=char::MAX)
            .filter(|c| draws_blank(*c) != listed.is_match(c.encode_utf8(&mut buffer)))
            .map(|c| format!("U+{:04X}", u32::from(c)))
            .collect();
        assert!(wrong.is_empty(), "{wrong:?}");
    }
}
