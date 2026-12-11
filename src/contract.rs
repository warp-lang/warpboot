//! The two versions this compiler speaks.
//!
//! The language and the contract are versioned independently ([versions.md]),
//! and a contract version applies to the language version it was cut against
//! and every later one. Both are recorded here and neither is derived from the
//! other.
//!
//! [versions.md]: https://github.com/warp-lang/warp/blob/main/docs/versions.md

/// The language version implemented, as pinned by [`SPEC.lock`](../SPEC.lock).
pub const LANGUAGE: &str = "0.1.0";

/// The contract version spoken, from the contract's header.
pub const CONTRACT: &str = "2.0.0";

/// Why a string is not a version this compiler can speak.
#[derive(Debug, PartialEq, Eq)]
pub enum VersionError {
    /// The string does not parse as `MAJOR.MINOR.PATCH`.
    Malformed(String),
    /// The string parses, but its major is not the one this compiler speaks.
    Unsupported { asked: String, spoke: String },
}

impl std::fmt::Display for VersionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VersionError::Malformed(version) => {
                write!(f, "`{version}` is not a semantic version")
            }
            VersionError::Unsupported { asked, spoke } => write!(
                f,
                "contract {asked} is not spoken here; this compiler speaks contract {spoke}"
            ),
        }
    }
}

/// Accepts a contract version the compiler speaks, or says why it does not.
///
/// A client names the contract it was written against; anything in the same
/// major is answered, because a minor version only ever adds. A different major
/// is refused rather than approximated (contract §10).
pub fn accept_contract(asked: &str) -> Result<(), VersionError> {
    let asked_major = major(asked)?;
    let spoke_major = major(CONTRACT).expect("CONTRACT is a literal major.minor.patch");

    if asked_major == spoke_major {
        Ok(())
    } else {
        Err(VersionError::Unsupported {
            asked: asked.to_owned(),
            spoke: CONTRACT.to_owned(),
        })
    }
}

/// The major component of a `MAJOR.MINOR.PATCH` version.
pub fn major(version: &str) -> Result<u32, VersionError> {
    let mut parts = version.split('.');

    let major = parts.next().and_then(|part| part.parse::<u32>().ok());
    let minor = parts.next().and_then(|part| part.parse::<u32>().ok());
    let patch = parts.next().and_then(|part| part.parse::<u32>().ok());

    match (major, minor, patch, parts.next()) {
        (Some(major), Some(_), Some(_), None) => Ok(major),
        _ => Err(VersionError::Malformed(version.to_owned())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_the_major_it_speaks() {
        assert_eq!(accept_contract(CONTRACT), Ok(()));

        let major = major(CONTRACT).expect("CONTRACT is a version");
        assert_eq!(
            accept_contract(&format!("{major}.9.4")),
            Ok(()),
            "a minor only adds, so any minor in this major is answerable"
        );
    }

    #[test]
    fn refuses_another_major() {
        let next = format!(
            "{}.0.0",
            major(CONTRACT).expect("CONTRACT is a version") + 1
        );

        assert_eq!(
            accept_contract(&next),
            Err(VersionError::Unsupported {
                asked: next.clone(),
                spoke: CONTRACT.to_owned(),
            })
        );
    }

    #[test]
    fn refuses_something_that_is_not_a_version() {
        assert_eq!(
            accept_contract("1.0"),
            Err(VersionError::Malformed("1.0".to_owned()))
        );
        assert_eq!(
            accept_contract("v1.0.0"),
            Err(VersionError::Malformed("v1.0.0".to_owned()))
        );
    }

    #[test]
    fn the_versions_are_themselves_versions() {
        assert!(major(LANGUAGE).is_ok());
        assert!(major(CONTRACT).is_ok());
    }
}
