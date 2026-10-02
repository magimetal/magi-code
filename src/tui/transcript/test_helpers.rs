use super::TranscriptEntries;

impl TranscriptEntries {
    pub(crate) fn contains(&self, rendered: &str) -> bool {
        self.iter().any(|entry| entry == rendered)
    }

    pub(crate) fn join(&self, separator: &str) -> String {
        self.iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(separator)
    }
}
