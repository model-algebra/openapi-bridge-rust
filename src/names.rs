//! Names in the API derived from model names.

use std::sync::LazyLock;

use regex::Regex;

use crate::Error;

static WORD_SEPARATOR: LazyLock<Regex> = LazyLock::new(|| Regex::new("[^A-Za-z0-9]+").unwrap());
static COMPONENT: LazyLock<Regex> = LazyLock::new(|| Regex::new("^[A-Za-z][A-Za-z0-9]*$").unwrap());
static WORD_BOUNDARY: LazyLock<Regex> = LazyLock::new(|| Regex::new("([a-z0-9])([A-Z])").unwrap());
static PLURAL_ES: LazyLock<Regex> = LazyLock::new(|| Regex::new("(?i)(s|x|z|ch|sh)$").unwrap());
static PLURAL_IES: LazyLock<Regex> = LazyLock::new(|| Regex::new("(?i)[^aeiou]y$").unwrap());

/// Model name to the name of its schema component: "User db model" becomes "UserDbModel".
pub fn component_name(model_name: &str) -> Result<String, Error> {
    let name: String = WORD_SEPARATOR
        .split(model_name)
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            let first = chars.next().unwrap().to_ascii_uppercase();
            std::iter::once(first).chain(chars).collect::<String>()
        })
        .collect();
    if !COMPONENT.is_match(&name) {
        return Err(Error::Invalid(format!(
            "Model name {model_name:?} cannot be turned into a schema name"
        )));
    }
    Ok(name)
}

/// English plural of a word, for the simple cases: user -> users, category -> categories, box -> boxes.
pub fn plural(word: &str) -> String {
    if PLURAL_ES.is_match(word) {
        format!("{word}es")
    } else if PLURAL_IES.is_match(word) {
        format!("{}ies", &word[..word.len() - 1])
    } else {
        format!("{word}s")
    }
}

/// Path of the collection of a model: UserProfile -> /user-profiles.
pub fn collection_path(model_name: &str) -> Result<String, Error> {
    let kebab = WORD_BOUNDARY
        .replace_all(&component_name(model_name)?, "$1-$2")
        .to_lowercase();
    Ok(format!("/{}", plural(&kebab)))
}
