//! Supported Vitality economy profile fields shared by Blueprint validation
//! and server application.
//!
//! Only three active-profile fields are applied by the server:
//! `stamina_regen_max`, `max_stamina` and `stamina_regen_interval_seconds`.
//! Everything else stays preview/storage-only and is reported unsupported.

use serde_json::Value;
use std::collections::BTreeMap;

pub const STAMINA_REGEN_MAX_FIELD: &str = "stamina_regen_max";
pub const MAX_STAMINA_FIELD: &str = "max_stamina";
pub const STAMINA_REGEN_INTERVAL_SECONDS_FIELD: &str = "stamina_regen_interval_seconds";

pub const SUPPORTED_STAMINA_FIELDS: [&str; 3] = [
    STAMINA_REGEN_MAX_FIELD,
    MAX_STAMINA_FIELD,
    STAMINA_REGEN_INTERVAL_SECONDS_FIELD,
];

pub const MAX_STAMINA_CEILING: u64 = 1_000_000;
pub const MAX_STAMINA_REGEN_INTERVAL_SECONDS: u64 = 86_400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StaminaValues {
    pub regen_cap: u32,
    pub max_stamina: u32,
    pub regen_interval_seconds: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaminaOverrides {
    pub regen_cap: Option<u32>,
    pub max_stamina: Option<u32>,
    pub regen_interval_seconds: Option<u64>,
}

impl Default for StaminaOverrides {
    fn default() -> Self {
        Self {
            regen_cap: None,
            max_stamina: None,
            regen_interval_seconds: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaminaFieldError(pub String);

fn parse_integer(v: &Value) -> Option<u64> {
    match v {
        Value::Number(n) => n.as_u64().or_else(|| {
            let f = n.as_f64()?;
            (f.is_finite() && f >= 0.0 && f.fract() == 0.0 && f <= 1e15)
                .then_some(f as u64)
        }),
        Value::String(s) => {
            let t = s.trim();
            t.parse::<u64>().ok().or_else(|| {
                let f: f64 = t.parse().ok()?;
                (f.is_finite() && f >= 0.0 && f.fract() == 0.0 && f <= 1e15)
                    .then_some(f as u64)
            })
        }
        _ => None,
    }
}

/// Validate one supported field value on its own bounds:
/// stamina_regen_max in 1..=1_000_000, max_stamina in 1..=1_000_000,
/// stamina_regen_interval_seconds in 1..=86400.
pub fn parse_stamina_field(field: &str, value: &Value) -> Result<u64, StaminaFieldError> {
    let raw = parse_integer(value).ok_or_else(|| {
        StaminaFieldError(format!("{field} must be a non-negative integer"))
    })?;
    match field {
        STAMINA_REGEN_MAX_FIELD => {
            if raw == 0 || raw > MAX_STAMINA_CEILING {
                return Err(StaminaFieldError(format!(
                    "{field} must be in 1..={MAX_STAMINA_CEILING} (got {raw})"
                )));
            }
        }
        MAX_STAMINA_FIELD => {
            if raw == 0 || raw > MAX_STAMINA_CEILING {
                return Err(StaminaFieldError(format!(
                    "{field} must be in 1..={MAX_STAMINA_CEILING} (got {raw})"
                )));
            }
        }
        STAMINA_REGEN_INTERVAL_SECONDS_FIELD => {
            if raw == 0 || raw > MAX_STAMINA_REGEN_INTERVAL_SECONDS {
                return Err(StaminaFieldError(format!(
                    "{field} must be in 1..={MAX_STAMINA_REGEN_INTERVAL_SECONDS} (got {raw})"
                )));
            }
        }
        _ => {
            return Err(StaminaFieldError(format!(
                "{field} is not a supported economy field"
            )))
        }
    }
    Ok(raw)
}

/// Resolve the supported override fields against an authored baseline.
/// Fields are applied in fixed order (regen cap, max stamina, regen interval).
/// A field that fails parsing/bounds/cross-field (`max >= regen`) is ignored
/// with a warning and the previous (authored or accepted) value is kept.
/// Returns the resolved values, applied field names and warnings in field order.
pub fn apply_stamina_overrides(
    base: StaminaValues,
    fields: &BTreeMap<String, Value>,
) -> (StaminaValues, Vec<String>, Vec<String>) {
    let mut out = base;
    let mut applied = Vec::new();
    let mut warnings = Vec::new();

    if let Some(v) = fields.get(STAMINA_REGEN_MAX_FIELD) {
        match parse_stamina_field(STAMINA_REGEN_MAX_FIELD, v) {
            Ok(raw) => {
                let raw = raw as u32;
                if raw > out.max_stamina {
                    warnings.push(format!(
                        "economy: ignoring {STAMINA_REGEN_MAX_FIELD}={raw}: exceeds max_stamina {}",
                        out.max_stamina
                    ));
                } else {
                    out.regen_cap = raw;
                    applied.push(STAMINA_REGEN_MAX_FIELD.to_string());
                }
            }
            Err(e) => warnings.push(format!("economy: ignoring {}: {}", e.0, v)),
        }
    }

    if let Some(v) = fields.get(MAX_STAMINA_FIELD) {
        match parse_stamina_field(MAX_STAMINA_FIELD, v) {
            Ok(raw) => {
                let raw = raw as u32;
                if raw < out.regen_cap {
                    warnings.push(format!(
                        "economy: ignoring {MAX_STAMINA_FIELD}={raw}: below stamina_regen_max {}",
                        out.regen_cap
                    ));
                } else {
                    out.max_stamina = raw;
                    applied.push(MAX_STAMINA_FIELD.to_string());
                }
            }
            Err(e) => warnings.push(format!("economy: ignoring {}: {}", e.0, v)),
        }
    }

    if let Some(v) = fields.get(STAMINA_REGEN_INTERVAL_SECONDS_FIELD) {
        match parse_stamina_field(STAMINA_REGEN_INTERVAL_SECONDS_FIELD, v) {
            Ok(raw) => {
                out.regen_interval_seconds = raw;
                applied.push(STAMINA_REGEN_INTERVAL_SECONDS_FIELD.to_string());
            }
            Err(e) => warnings.push(format!("economy: ignoring {}: {}", e.0, v)),
        }
    }

    (out, applied, warnings)
}

/// Validate the supported fields of one economy profile for Blueprint's
/// `applied_fields` / `unsupported_fields` reporting. Bounds are checked per
/// field; when both regen cap and max stamina are present the cross-field
/// `max >= regen` constraint is enforced as well.
pub fn profile_stamina_fields(
    fields: &BTreeMap<String, Value>,
) -> (Vec<String>, Vec<(String, String)>) {
    let mut applied = Vec::new();
    let mut invalid: Vec<(String, String)> = Vec::new();
    let mut parsed = BTreeMap::<String, u64>::new();
    for field in SUPPORTED_STAMINA_FIELDS {
        let Some(v) = fields.get(field) else { continue };
        match parse_stamina_field(field, v) {
            Ok(raw) => {
                parsed.insert(field.to_string(), raw);
            }
            Err(e) => invalid.push((field.to_string(), e.0)),
        }
    }
    if let (Some(r), Some(m)) = (
        parsed.get(STAMINA_REGEN_MAX_FIELD).copied(),
        parsed.get(MAX_STAMINA_FIELD).copied(),
    ) {
        if m < r {
            invalid.push((
                MAX_STAMINA_FIELD.to_string(),
                format!("{MAX_STAMINA_FIELD}={m} is below {STAMINA_REGEN_MAX_FIELD}={r}"),
            ));
            parsed.remove(MAX_STAMINA_FIELD);
        }
    }
    for field in SUPPORTED_STAMINA_FIELDS {
        if parsed.contains_key(field) {
            applied.push(field.to_string());
        }
    }
    (applied, invalid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn map(pairs: &[(&str, Value)]) -> BTreeMap<String, Value> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect()
    }

    #[test]
    fn parses_bounds_for_supported_fields() {
        assert_eq!(parse_stamina_field(STAMINA_REGEN_MAX_FIELD, &json!(300)), Ok(300));
        assert_eq!(parse_stamina_field(MAX_STAMINA_FIELD, &json!("9999")), Ok(9999));
        assert_eq!(parse_stamina_field(STAMINA_REGEN_INTERVAL_SECONDS_FIELD, &json!(60)), Ok(60));
        assert!(parse_stamina_field(STAMINA_REGEN_MAX_FIELD, &json!(0)).is_err());
        assert!(parse_stamina_field(MAX_STAMINA_FIELD, &json!(1_000_001)).is_err());
        assert!(parse_stamina_field(STAMINA_REGEN_INTERVAL_SECONDS_FIELD, &json!(86401)).is_err());
        assert!(parse_stamina_field(STAMINA_REGEN_INTERVAL_SECONDS_FIELD, &json!(0)).is_err());
        assert!(parse_stamina_field("other", &json!(1)).is_err());
        assert!(parse_stamina_field(STAMINA_REGEN_MAX_FIELD, &json!(1.5)).is_err());
    }

    #[test]
    fn applies_overrides_over_baseline_and_rejects_cross_field_violation() {
        let base = StaminaValues {
            regen_cap: 240,
            max_stamina: 9999,
            regen_interval_seconds: 360,
        };
        let (out, applied, warnings) = apply_stamina_overrides(
            base,
            &map(&[
                (STAMINA_REGEN_MAX_FIELD, json!(300)),
                (MAX_STAMINA_FIELD, json!(5000)),
                (STAMINA_REGEN_INTERVAL_SECONDS_FIELD, json!(120)),
            ]),
        );
        assert_eq!(
            out,
            StaminaValues {
                regen_cap: 300,
                max_stamina: 5000,
                regen_interval_seconds: 120
            }
        );
        assert_eq!(applied.len(), 3);
        assert!(warnings.is_empty());

        // Invalid values fall back to baseline, one warning each.
        let (out2, applied2, warnings2) = apply_stamina_overrides(
            base,
            &map(&[
                (STAMINA_REGEN_MAX_FIELD, json!("bogus")),
                (MAX_STAMINA_FIELD, json!(100)),
                (STAMINA_REGEN_INTERVAL_SECONDS_FIELD, json!(99999)),
            ]),
        );
        assert_eq!(out2, base);
        assert!(applied2.is_empty());
        assert_eq!(warnings2.len(), 3);
    }

    #[test]
    fn profile_fields_report_only_present_valid_supported_fields() {
        let (applied, invalid) = profile_stamina_fields(&map(&[
            (STAMINA_REGEN_MAX_FIELD, json!(240)),
            (MAX_STAMINA_FIELD, json!(120)),
            ("vitality_cap", json!(100)),
        ]));
        assert_eq!(applied, vec![STAMINA_REGEN_MAX_FIELD.to_string()]);
        assert_eq!(invalid.len(), 1);
        assert_eq!(invalid[0].0, MAX_STAMINA_FIELD);

        let (applied2, invalid2) = profile_stamina_fields(&map(&[
            (STAMINA_REGEN_MAX_FIELD, json!(240)),
            (MAX_STAMINA_FIELD, json!(2400)),
            (STAMINA_REGEN_INTERVAL_SECONDS_FIELD, json!(360)),
        ]));
        assert_eq!(applied2.len(), 3);
        assert!(invalid2.is_empty());
    }
}
