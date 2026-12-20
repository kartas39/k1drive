//! The JSON of an answer, read as a type ([`read_json`]); and of one that cannot be read, what
//! could not be: the log of a person whose account answers something new has to say it, for
//! nobody else can ask their account.
//!
//! **State owned:** none.
//!
//! **What is told of an answer** ([`UnreadableAnswer`]) is the path of the field, what was found
//! there and its line and column, or why the body did not come whole. Never the address, whose
//! query may carry a token, and never the body: of it, only the one value that does not fit.
//!
//! **Tested without the rest:**
// test: a_value_that_does_not_fit_is_told_with_its_field_and_place
// test: what_is_no_json_is_told_with_its_place
// test: a_body_cut_short_is_told_with_its_cause_and_without_the_address

use std::error::Error;

use serde::de::DeserializeOwned;

/// Why the JSON of an answer could not be read, as the log says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadableAnswer(String);

impl std::fmt::Display for UnreadableAnswer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl Error for UnreadableAnswer {}

/// The body of `response`, read whole as a `T`.
pub async fn read_json<T: DeserializeOwned>(response: reqwest::Response) -> Result<T, UnreadableAnswer> {
    let body = response.bytes().await.map_err(|error| UnreadableAnswer(describe_with_causes(&error.without_url())))?;
    let mut json = serde_json::Deserializer::from_slice(&body);
    // `value[17].size: invalid value: …, expected … at line 1 column 136`.
    let answer = serde_path_to_error::deserialize(&mut json).map_err(|error| UnreadableAnswer(error.to_string()))?;
    json.end().map_err(|error| UnreadableAnswer(error.to_string()))?;
    Ok(answer)
}

/// `error` and what caused it, each after the one it caused: `reqwest` says a body cut short,
/// one that timed out and a connection reset in the same words, and the reason in a cause.
fn describe_with_causes(error: &dyn Error) -> String {
    let mut text = error.to_string();
    let mut cause = error.source();
    while let Some(error) = cause {
        text.push_str(": ");
        text.push_str(&error.to_string());
        cause = error.source();
    }
    text
}

#[cfg(test)]
mod tests;
