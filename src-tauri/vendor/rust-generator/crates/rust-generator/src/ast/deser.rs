//! Custom deserializers for AST optional fields.
//!
//! Each handles `null` → `None` and absent → `None` (when used with `#[serde(default)]`).

use serde::{Deserialize, Deserializer};

/// Deserialize an optional string field (suffix, encoding, optional `name`).
///
/// - `null` → `None`
/// - absent (with `#[serde(default)]`) → `None`
/// - string → `Some(string)`
pub fn opt_string<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer)
}

/// Deserialize an optional bool field (is_macro).
///
/// - `null` → `None`
/// - absent (with `#[serde(default)]`) → `None`
/// - bool → `Some(bool)`
pub fn opt_bool<'de, D>(deserializer: D) -> Result<Option<bool>, D::Error>
where
    D: Deserializer<'de>,
{
    Option::<bool>::deserialize(deserializer)
}
