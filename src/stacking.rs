//! Stacking: how the values one entry's mixins give a field combine, by a file set's `stacking.scaffold`.

use serde::Deserialize;

use crate::de::from_str;
use crate::faults::{Fault, FaultKind};
use crate::fields::word;
use crate::origins::Word;
use crate::{FastSet, Schema};

/// One field's rule, from a `stacking.scaffold` line `(part: "Catches", field: "0", rule: Add(cap: 400))`.
#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct StackRule {
    pub part: String,
    /// A named field, or a tuple part's index.
    pub field: String,
    pub rule: Rule,
}

/// How the values one entry's mixins give a field combine.
#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub enum Rule {
    /// The inherited whole number (0 when nothing above has it) plus every mixin's, a negative one
    /// cancelling, held to `cap` from above.
    Add { cap: i64 },
    /// A rung on `ladder`: from the inherited rung (`neutral` when nothing above has it), each mixin's rung moves it by
    /// its distance from `neutral`, held at the ladder's ends. Each rung is one word: a plain word (ASCII
    /// letters, digits, `_`, `.`, `+` and `-`) or text the crate's decoder reads as exactly one complete value with no
    /// trivia around it, such as `"lo"`, `'x'` or `[1, 2]`. A ladder without its neutral rung, with a rung twice, or
    /// with a rung that is not one word is refused when the stacking file is read, a fault on that file with the rule
    /// left out.
    Step { ladder: Vec<String>, neutral: String },
}

/// The stacking rules a file set reads by. The list is the crate's to hold: code outside reads it by
/// `rules` and cannot make or change one.
///
/// ```compile_fail,E0423
/// let stacking = scofflaw::Stacking(Vec::new());
/// ```
///
/// ```
/// assert!(scofflaw::Stacking::default().rules().is_empty());
/// ```
#[derive(Default, Debug, Clone)]
pub struct Stacking(Vec<StackRule>);

impl Stacking {
    /// The rules, in the order the stacking files gave them.
    pub fn rules(&self) -> &[StackRule] {
        &self.0
    }
}

/// The name of a file of stacking rules. A file is one by its whole name or by the last piece of its path
/// (`is_stacking_file`), never by its last letters.
pub const STACKING_FILE: &str = "stacking.scaffold";

/// Whether `name` names a file of stacking rules: `stacking.scaffold` itself, or a path whose last piece is that, the
/// piece split off at a `/` or at a `\`. A name that only ends in those letters, `restacking.scaffold`
/// among them, names a file of entries.
///
/// ```
/// assert!(scofflaw::is_stacking_file("stacking.scaffold"));
/// assert!(scofflaw::is_stacking_file("mods/a/stacking.scaffold"));
/// assert!(scofflaw::is_stacking_file(r"mods\a\stacking.scaffold"));
/// assert!(!scofflaw::is_stacking_file("restacking.scaffold"));
/// ```
#[must_use]
pub fn is_stacking_file(name: &str) -> bool {
    name.strip_suffix(STACKING_FILE).is_some_and(|folder| folder.is_empty() || folder.ends_with(['/', '\\']))
}

/// A ladder's rungs as the kinds hold them.
fn words(ladder: &[String]) -> Vec<Word> {
    ladder.iter().map(|rung| rung.as_str().into()).collect()
}

/// The fault of a ladder that holds a rung that is not one word (`fields::word`), its first such rung named.
fn not_one_word(ladder: &[String]) -> Option<FaultKind> {
    let rung = ladder.iter().find(|rung| !word(rung))?;
    Some(FaultKind::RuleRungNotWord { ladder: words(ladder), rung: rung.as_str().into() })
}

/// The rules of each stacking file in `files`, read by scofflaw's own decoder (docs/SPEC.md,
/// P-stacking-file), a later rule for the same field standing over an earlier. A file the subset refuses faults whole;
/// a bad rule is a fault on its file and is left out: a part or field the schema lacks, and a `Step` ladder without its
/// neutral rung, with a rung twice, or, those two passed, with a rung that is not one word.
pub(crate) fn stacking_of(schema: &dyn Schema, files: &[(&str, &str)], faults: &mut Vec<Fault>) -> Stacking {
    let mut rules = Vec::new();
    for (file, text) in files.iter().filter(|(file, _)| is_stacking_file(file)) {
        let list: Vec<StackRule> = match from_str(text) {
            Ok(list) => list,
            Err(error) => {
                faults.push(Fault::of_file(file, FaultKind::StackingFileRefused { error: Box::new(error) }));
                continue;
            }
        };
        for rule in list {
            let id = format!("{}.{}", rule.part, rule.field);
            let wrong = if schema.knows(&rule.part) {
                if schema.fields(&rule.part).is_some_and(|names| !names.contains(&rule.field)) {
                    let kind = FaultKind::RuleNoField {
                        part: rule.part.as_str().into(),
                        field: rule.field.as_str().into(),
                    };
                    faults.push(Fault::of_kind(file, &id, kind));
                    continue;
                }
                match &rule.rule {
                    Rule::Add { .. } => None,
                    Rule::Step { ladder, neutral } => {
                        if !ladder.contains(neutral) {
                            Some(FaultKind::RuleNoNeutral {
                                neutral: neutral.as_str().into(),
                                ladder: words(ladder),
                            })
                        } else {
                            // Each rung met so far, so a rung twice is found in one pass of the ladder, not a scan of
                            // the rungs before each.
                            let mut met: FastSet<&str> = FastSet::default();
                            ladder
                                .iter()
                                .find(|rung| !met.insert(rung.as_str()))
                                .map(|rung| FaultKind::RuleRungTwice {
                                    ladder: words(ladder),
                                    rung: rung.as_str().into(),
                                })
                                .or_else(|| not_one_word(ladder))
                        }
                    }
                }
            } else {
                Some(FaultKind::RuleNoPart { part: rule.part.as_str().into() })
            };
            match wrong {
                Some(kind) => faults.push(Fault::of_kind(file, &id, kind)),
                None => rules.push(rule),
            }
        }
    }
    Stacking(rules)
}
