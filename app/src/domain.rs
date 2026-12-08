//! Domain types. Validation happens when a value is created, so a `Currency`
//! or `CardNumber` that exists is always valid.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, de};

/// ISO 4217 currency code, e.g. "EUR". Shape check only: three uppercase
/// letters, the same rule as the database CHECK constraint (Phase 2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Currency(String);

impl Currency {
    pub fn parse(s: &str) -> Option<Self> {
        let ok = s.len() == 3 && s.bytes().all(|b| b.is_ascii_uppercase());
        ok.then(|| Self(s.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for Currency {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Self::parse(&s)
            .ok_or_else(|| de::Error::custom("currency must be a 3-letter ISO 4217 code"))
    }
}

/// A card number (PAN). Deliberately has no `Serialize`, and its `Debug` and
/// `Display` print only the last four digits, so the full number can't reach
/// logs or responses by accident (PCI-DSS Req 3.3/3.4).
pub struct CardNumber(String);

impl CardNumber {
    /// 12 to 19 digits that pass the Luhn checksum.
    pub fn parse(s: &str) -> Option<Self> {
        let ok =
            (12..=19).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit()) && luhn_valid(s);
        ok.then(|| Self(s.to_owned()))
    }

    pub fn last4(&self) -> &str {
        &self.0[self.0.len() - 4..]
    }

    /// The full number. Crate-private, and used in one place only: sending it
    /// to Vault for encryption (`vault::VaultClient::protect`).
    pub(crate) fn digits(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for CardNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "CardNumber(****{})", self.last4())
    }
}

impl fmt::Display for CardNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "****{}", self.last4())
    }
}

impl<'de> Deserialize<'de> for CardNumber {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        // The error message must never include the input: it may be a real PAN.
        Self::parse(&s).ok_or_else(|| {
            de::Error::custom("card_number must be 12-19 digits and pass the Luhn check")
        })
    }
}

/// Luhn checksum: from the right, double every second digit (subtract 9 if
/// the result is over 9), sum everything, and the total must end in 0.
fn luhn_valid(digits: &str) -> bool {
    let sum: u32 = digits
        .bytes()
        .rev()
        .enumerate()
        .map(|(i, b)| {
            let d = u32::from(b - b'0');
            match (i % 2, d * 2) {
                (1, doubled) if doubled > 9 => doubled - 9,
                (1, doubled) => doubled,
                _ => d,
            }
        })
        .sum();
    sum.is_multiple_of(10)
}

/// Lifecycle of a payment. `Pending` means "outcome unknown", and becomes
/// `Failed` only once the acquirer confirms there was no charge (Phase 6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PaymentStatus {
    Pending,
    Authorized,
    Declined,
    Failed,
}

impl PaymentStatus {
    /// From the database's text column.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "pending" => Some(Self::Pending),
            "authorized" => Some(Self::Authorized),
            "declined" => Some(Self::Declined),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }

    /// Used as a metrics label and stored in the database.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Authorized => "authorized",
            Self::Declined => "declined",
            Self::Failed => "failed",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_test_card_numbers() {
        for pan in ["4111111111111111", "5555555555554444", "378282246310005"] {
            assert!(CardNumber::parse(pan).is_some(), "{pan} should be valid");
        }
    }

    #[test]
    fn rejects_bad_card_numbers() {
        for pan in [
            "4111111111111112",
            "4111",
            "4111-1111-1111-1111",
            "",
            "41111111111111111111",
        ] {
            assert!(CardNumber::parse(pan).is_none(), "{pan} should be invalid");
        }
    }

    #[test]
    fn card_number_prints_masked() {
        let pan = CardNumber::parse("4111111111111111").unwrap();
        assert_eq!(pan.to_string(), "****1111");
        assert_eq!(format!("{pan:?}"), "CardNumber(****1111)");
    }

    #[test]
    fn currency_shape() {
        assert!(Currency::parse("EUR").is_some());
        for bad in ["eur", "EURO", "E1R", ""] {
            assert!(Currency::parse(bad).is_none(), "{bad} should be invalid");
        }
    }
}
