//! Preserve the wire representation for existing numeric divisions while
//! encoding larger shares as the canonical decimal used for rules counts.
use super::{RulesCount, RulesInteger};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[derive(Deserialize)]
#[serde(untagged)]
enum Amount {
    Numeric(u16),
    Exact(RulesCount),
}

impl Amount {
    fn value(self) -> RulesInteger {
        match self {
            Self::Numeric(value) => i64::from(value).into(),
            Self::Exact(count) => count.0,
        }
    }
}

struct WireAmount<'a>(&'a RulesInteger);

impl Serialize for WireAmount<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if let Some(value) = self.0.to_usize().and_then(|v| u16::try_from(v).ok()) {
            serializer.serialize_u16(value)
        } else {
            self.0.serialize(serializer)
        }
    }
}

pub(super) fn serialize<S: Serializer>(
    value: &RulesInteger,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    WireAmount(value).serialize(serializer)
}

pub(super) fn deserialize<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<RulesInteger, D::Error> {
    Amount::deserialize(deserializer).map(Amount::value)
}

pub(super) mod optional {
    use super::*;

    pub(crate) fn serialize<S: Serializer>(
        value: &Option<RulesInteger>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        value.as_ref().map(WireAmount).serialize(serializer)
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<RulesInteger>, D::Error> {
        Option::<Amount>::deserialize(deserializer).map(|value| value.map(Amount::value))
    }
}

pub(super) mod shares {
    use super::*;

    pub(crate) fn serialize<S: Serializer>(
        values: &[RulesInteger],
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(values.iter().map(WireAmount))
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Vec<RulesInteger>, D::Error> {
        Vec::<Amount>::deserialize(deserializer)
            .map(|amounts| amounts.into_iter().map(Amount::value).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Serialize, Deserialize)]
    struct Shares(#[serde(with = "shares")] Vec<RulesInteger>);

    #[test]
    fn division_preserves_legacy_numbers_and_exact_large_shares() {
        let raw = r#"[1,65535,"65536","90071992547409930000000001"]"#;
        let parsed: Shares = serde_json::from_str(raw).unwrap();
        assert_eq!(serde_json::to_string(&parsed).unwrap(), raw);
        for bad in [
            r#"["01"]"#,
            r#"["-1"]"#,
            "[-1]",
            "[1.5]",
            "[9007199254740993]",
        ] {
            assert!(serde_json::from_str::<Shares>(bad).is_err());
        }
    }
}
