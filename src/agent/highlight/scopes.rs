//! Which of the seven colour roles a TextMate scope stack takes
//! (`agents-code-highlighting`, design decision 6).
//!
//! The table is the `tokenColors` of the reference's `github-light` and
//! `github-dark` themes, grouped by the colour they give (read from
//! Shiki's bundled `github-light.json` and `github-dark.json` for the
//! mapping only; nothing is copied). A rule that gives the theme's own
//! foreground is a rule too, with no role, so `variable.other` stays plain
//! though `variable` is a colour.
//!
//! The rule is VS Code's and Shiki's: the innermost scope of the stack that
//! some rule matches decides, and among the rules matching it the one
//! whose scope has the most segments wins, then the one with the most
//! parent scopes (`string variable` has one). A rule's scope matches a
//! stack's when it is the stack's scope or a dotted prefix of it.
//!
//! Pure: scope names in, a role out (`fcis R1`).

use brindle_ui::CodeToken;

/// What a rule gives: a role, or the code's own foreground.
type Gives = Option<CodeToken>;

/// One rule of the table: the scope it colours, the scopes that must be
/// above it in the stack (in order, not necessarily adjacent), and what it
/// gives.
struct Rule {
    parents: &'static [&'static str],
    scope: &'static str,
    gives: Gives,
}

const fn rule(scope: &'static str, gives: Gives) -> Rule {
    Rule { parents: &[], scope, gives }
}

const fn under(parents: &'static [&'static str], scope: &'static str, gives: Gives) -> Rule {
    Rule { parents, scope, gives }
}

const COMMENT: Gives = Some(CodeToken::Comment);
const KEYWORD: Gives = Some(CodeToken::Keyword);
const STRING: Gives = Some(CodeToken::String);
const CONSTANT: Gives = Some(CodeToken::Constant);
const ENTITY: Gives = Some(CodeToken::Entity);
const VARIABLE: Gives = Some(CodeToken::Variable);
const TAG: Gives = Some(CodeToken::Tag);
const PLAIN: Gives = None;

/// The table. Every row is one of the two themes' `tokenColors` scopes
/// (their colours agree, but for the dark theme's lighter regular
/// expressions, which are `string` here), with the role its colour is in
/// `Tokens::neutral_light` and `neutral_dark`.
///
/// The themes colour a few things no role stands for: an `invalid` scope in
/// a red of its own, a bold heading or an italic as a weight or a slope,
/// and a regular expression's escape in the tag's green but bold. Weights
/// and slopes are not tokens, so those are drawn in the foreground
/// (`invalid.*`, `markup.bold`, `markup.italic`) or in their role's colour
/// (`markup.heading`).
const RULES: &[Rule] = &[
    // comment
    rule("comment", COMMENT),
    rule("punctuation.definition.comment", COMMENT),
    rule("string.comment", COMMENT),
    // constant
    rule("constant", CONSTANT),
    rule("entity.name.constant", CONSTANT),
    rule("variable.other.constant", CONSTANT),
    rule("variable.other.enummember", CONSTANT),
    rule("variable.language", CONSTANT),
    rule("support", CONSTANT),
    rule("support.constant", CONSTANT),
    rule("support.variable", CONSTANT),
    rule("meta.property-name", CONSTANT),
    rule("meta.module-reference", CONSTANT),
    under(&["string"], "variable", CONSTANT),
    rule("markup.heading", CONSTANT),
    under(&["markup.heading"], "entity.name", CONSTANT),
    rule("markup.inline.raw", CONSTANT),
    rule("meta.diff.header", CONSTANT),
    rule("meta.separator", CONSTANT),
    rule("meta.output", CONSTANT),
    // entity
    rule("entity", ENTITY),
    rule("entity.name", ENTITY),
    rule("meta.diff.range", ENTITY),
    // the foreground, where a broader rule would colour it
    rule("variable.parameter.function", PLAIN),
    rule("variable.other", PLAIN),
    rule("storage.modifier.package", PLAIN),
    rule("storage.modifier.import", PLAIN),
    rule("storage.type.java", PLAIN),
    rule("markup.bold", PLAIN),
    rule("markup.italic", PLAIN),
    rule("invalid", PLAIN),
    rule("message.error", PLAIN),
    // tag
    rule("entity.name.tag", TAG),
    rule("markup.quote", TAG),
    rule("markup.inserted", TAG),
    rule("meta.diff.header.to-file", TAG),
    rule("punctuation.definition.inserted", TAG),
    under(&["string.regexp"], "constant.character.escape", TAG),
    // keyword
    rule("keyword", KEYWORD),
    rule("storage", KEYWORD),
    rule("storage.type", KEYWORD),
    rule("markup.deleted", KEYWORD),
    rule("meta.diff.header.from-file", KEYWORD),
    rule("punctuation.definition.deleted", KEYWORD),
    // string
    rule("string", STRING),
    rule("punctuation.definition.string", STRING),
    under(&["string", "punctuation.section.embedded"], "source", STRING),
    rule("source.regexp", STRING),
    rule("string.regexp", STRING),
    rule("string.other.link", STRING),
    rule("constant.other.reference.link", STRING),
    // variable
    rule("variable", VARIABLE),
    rule("punctuation.definition.list.begin.markdown", VARIABLE),
    rule("markup.changed", VARIABLE),
    rule("punctuation.definition.changed", VARIABLE),
];

/// How many of the innermost scopes of a stack decide its role. No grammar
/// nests this many scopes between the one that is coloured and the ones
/// that qualify it, and the bound keeps a token's cost fixed.
pub const WINDOW: usize = 32;

/// Whether `rule_scope` is `scope` or a dotted prefix of it.
fn prefix_of(rule_scope: &str, scope: &str) -> bool {
    match scope.strip_prefix(rule_scope) {
        Some(rest) => rest.is_empty() || rest.starts_with('.'),
        None => false,
    }
}

/// How many dotted segments a scope name has.
fn segments(scope: &str) -> usize {
    scope.split('.').count()
}

/// Whether `rule`'s parents are all above the scope at `at`, in order.
fn parents_match(rule: &Rule, scopes: &[&str], at: usize) -> bool {
    let mut above = scopes[..at].iter().rev();
    rule.parents.iter().rev().all(|parent| above.any(|scope| prefix_of(parent, scope)))
}

/// The role a scope stack (outermost first) is drawn in, or `None` for the
/// code's own foreground. The innermost scope some rule matches decides;
/// of the rules that match it, the one with the most segments, then the
/// most parents.
pub fn role_for(scopes: &[&str]) -> Option<CodeToken> {
    // Only the innermost scopes are read: a stack of thousands (a line of
    // opening braces) would otherwise cost each token its depth.
    let scopes = &scopes[scopes.len().saturating_sub(WINDOW)..];
    for at in (0..scopes.len()).rev() {
        let scope = scopes[at];
        let best = RULES
            .iter()
            .filter(|rule| prefix_of(rule.scope, scope) && parents_match(rule, scopes, at))
            .max_by_key(|rule| (segments(rule.scope), rule.parents.len()));
        if let Some(rule) = best {
            return rule.gives;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_stack_and_unknown_scopes_are_plain() {
        assert_eq!(role_for(&[]), None);
        assert_eq!(role_for(&["source.rust", "meta.function.rust", "punctuation.section.block.begin.rust"]), None);
        assert_eq!(role_for(&["source.rust", "meta.block.rust"]), None);
    }

    #[test]
    fn each_role_has_a_scope() {
        let cases = [
            ("comment.line.double-slash.rust", Some(CodeToken::Comment)),
            ("punctuation.definition.comment.rust", Some(CodeToken::Comment)),
            ("keyword.control.rust", Some(CodeToken::Keyword)),
            ("storage.type.function.rust", Some(CodeToken::Keyword)),
            ("storage.modifier.rust", Some(CodeToken::Keyword)),
            ("markup.deleted.diff", Some(CodeToken::Keyword)),
            ("string.quoted.double.rust", Some(CodeToken::String)),
            ("punctuation.definition.string.begin.rust", Some(CodeToken::String)),
            ("string.regexp.js", Some(CodeToken::String)),
            ("constant.numeric.integer.rust", Some(CodeToken::Constant)),
            ("support.function.builtin.python", Some(CodeToken::Constant)),
            ("support.type.property-name.json", Some(CodeToken::Constant)),
            ("meta.property-name.css", Some(CodeToken::Constant)),
            ("markup.heading.markdown", Some(CodeToken::Constant)),
            ("entity.name.function.rust", Some(CodeToken::Entity)),
            ("entity.name.type.class.python", Some(CodeToken::Entity)),
            ("entity.other.attribute-name.html", Some(CodeToken::Entity)),
            ("variable.parameter.rust", Some(CodeToken::Variable)),
            ("variable.function.shell", Some(CodeToken::Variable)),
            ("markup.changed.diff", Some(CodeToken::Variable)),
            ("entity.name.tag.html", Some(CodeToken::Tag)),
            ("markup.inserted.diff", Some(CodeToken::Tag)),
        ];
        for (scope, role) in cases {
            assert_eq!(role_for(&["source.x", scope]), role, "{scope}");
        }
    }

    /// Design decision 6's checks: the most specific rule wins.
    #[test]
    fn the_most_specific_rule_wins() {
        // `variable` is a colour; `variable.language` is a constant;
        // `variable.other` and `variable.parameter.function` are the foreground.
        assert_eq!(role_for(&["source.x", "variable.other.readwrite.x"]), None);
        assert_eq!(role_for(&["source.x", "variable.parameter.function.x"]), None);
        assert_eq!(role_for(&["source.x", "variable.language.this.x"]), Some(CodeToken::Constant));
        assert_eq!(role_for(&["source.x", "variable.other.constant.x"]), Some(CodeToken::Constant));
        assert_eq!(role_for(&["source.x", "variable.parameter.x"]), Some(CodeToken::Variable));
        // `entity.name.tag` is a tag, `entity.name` an entity, `entity.other` an entity.
        assert_eq!(role_for(&["source.x", "entity.name.tag.x"]), Some(CodeToken::Tag));
        assert_eq!(role_for(&["source.x", "entity.name.function.x"]), Some(CodeToken::Entity));
        assert_eq!(role_for(&["source.x", "entity.name.constant.x"]), Some(CodeToken::Constant));
        // `storage.type` and `storage` are keywords, `storage.type.java` the foreground.
        assert_eq!(role_for(&["source.java", "storage.type.java"]), None);
        assert_eq!(role_for(&["source.java", "storage.type.generic.java"]), Some(CodeToken::Keyword));
        // A scope is matched by whole dotted segments: `keywordish` is no `keyword`.
        assert_eq!(role_for(&["source.x", "keywordish.x"]), None);
        assert_eq!(role_for(&["source.x", "comments.x"]), None);
    }

    #[test]
    fn the_innermost_matching_scope_decides() {
        // A string's quotes are the string; a comment inside a string is a comment.
        assert_eq!(
            role_for(&["source.x", "string.quoted.double.x", "punctuation.definition.string.begin.x"]),
            Some(CodeToken::String)
        );
        assert_eq!(role_for(&["source.x", "string.quoted.double.x", "comment.block.x"]), Some(CodeToken::Comment));
        // An inner scope no rule matches leaves the outer one's role.
        assert_eq!(role_for(&["source.x", "string.quoted.double.x", "meta.interpolation.x"]), Some(CodeToken::String));
        assert_eq!(role_for(&["source.x", "comment.block.x", "meta.todo.x"]), Some(CodeToken::Comment));
        // An inner scope a rule gives the foreground ends the outer role.
        assert_eq!(role_for(&["source.x", "string.quoted.x", "variable.other.x"]), None);
    }

    #[test]
    fn a_rule_with_parents_needs_them_above() {
        // `string variable`: a variable in a string is a constant, a variable elsewhere a variable.
        assert_eq!(role_for(&["source.x", "string.quoted.x", "variable.parameter.x"]), Some(CodeToken::Constant));
        assert_eq!(role_for(&["source.x", "meta.call.x", "variable.parameter.x"]), Some(CodeToken::Variable));
        // The parent is a scope above the leaf, not the leaf itself.
        assert_eq!(role_for(&["source.x", "variable.parameter.x"]), Some(CodeToken::Variable));
        // An escape inside a regular expression is a tag; anywhere else a constant.
        assert_eq!(role_for(&["source.x", "string.regexp.x", "constant.character.escape.x"]), Some(CodeToken::Tag));
        assert_eq!(role_for(&["source.x", "string.quoted.x", "constant.character.escape.x"]), Some(CodeToken::Constant));
        // A heading's entity name is the heading's colour, not an entity's.
        assert_eq!(role_for(&["text.md", "markup.heading.md", "entity.name.section.md"]), Some(CodeToken::Constant));
        // Source embedded in a string's interpolation keeps the string's colour,
        // and with no string above it has none (the parents are required).
        let embedded = ["source.x", "string.quoted.x", "punctuation.section.embedded.x", "source.x.embedded"];
        assert_eq!(role_for(&embedded), Some(CodeToken::String));
        let bare = ["source.x", "punctuation.section.embedded.x", "source.x.embedded"];
        assert_eq!(role_for(&bare), None);
        // `source.regexp` is a rule of its own, with no parents.
        assert_eq!(role_for(&["source.x", "source.regexp.x"]), Some(CodeToken::String));
    }

    /// The rows of the table and the roles the two themes give them
    /// (checked by hand against `github-light.json` and `github-dark.json`);
    /// each rule appears once.
    #[test]
    fn no_rule_is_listed_twice() {
        for (at, rule) in RULES.iter().enumerate() {
            for other in &RULES[..at] {
                assert!(
                    other.scope != rule.scope || other.parents != rule.parents,
                    "{} is listed twice",
                    rule.scope
                );
            }
        }
    }

    /// A stack deeper than any grammar's is read as quickly as a shallow one
    /// and never panics.
    #[test]
    fn a_very_deep_stack_reads() {
        let scopes: Vec<&str> = std::iter::repeat_n("meta.block.x", 10_000).collect();
        assert_eq!(role_for(&scopes), None);
    }
}
