use std::fmt;

/// Why a hook failed to install, in whole or in part.
#[derive(Debug, PartialEq, Eq)]
pub enum InstallError {
    /// An RVA from discovery points past the end of the image. A Retrofit bug.
    OutsideImage,
    AlreadyInstalled,
    /// The code discovery found does not have the shape this hook expects. A Retrofit bug.
    Shape(&'static str),
    /// A place in the game that could not be patched, with the reason.
    Place(String),
}

impl InstallError {
    /// Returns a `map_err` adapter that prefixes the error with the name of `place`.
    pub fn at<E: fmt::Display>(place: &str) -> impl Fn(E) -> Self {
        move |error| Self::Place(format!("{place}: {error}"))
    }
}

impl fmt::Display for InstallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutsideImage => f.write_str("a place lies outside the exe (a Retrofit bug)"),
            Self::AlreadyInstalled => f.write_str("installed twice (a Retrofit bug)"),
            Self::Shape(what) => write!(f, "{what} (a Retrofit bug)"),
            Self::Place(why) => f.write_str(why),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_that_could_not_be_changed_is_named_before_the_reason() {
        let failed: Result<(), _> = Err("it already holds 0x1234");
        assert_eq!(
            failed.map_err(InstallError::at("the slot")),
            Err(InstallError::Place(
                "the slot: it already holds 0x1234".to_owned()
            ))
        );
    }
}
