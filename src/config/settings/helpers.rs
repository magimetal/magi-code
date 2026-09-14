pub(super) fn default_file_autocomplete_respects_gitignore() -> bool {
    true
}

pub(super) fn is_false(value: &bool) -> bool {
    !*value
}

pub(super) fn is_true(value: &bool) -> bool {
    *value
}

pub(super) fn default_true() -> bool {
    true
}
