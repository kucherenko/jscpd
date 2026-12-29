//! Responses a recorded page load received more than once (`--har`).

use serde::Serialize;

/// One response body that came more than once: the same URL loaded again, or
/// the same content under several URLs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RepeatedResponse {
    /// How many responses had this body.
    pub count: usize,
    /// The names of its URLs, as the reports name the files, in the order
    /// the page asked for them.
    pub files: Vec<String>,
    /// Bytes of the decoded body, once.
    pub size: u64,
    /// Bytes all of these responses took over the network, headers included;
    /// a response from the browser's cache takes none. None when the
    /// recording does not say for every one of them.
    pub transferred: Option<u64>,
}

impl RepeatedResponse {
    /// Bytes of the copies after the first, decoded.
    pub fn extra(&self) -> u64 {
        self.size * (self.count as u64).saturating_sub(1)
    }
}
