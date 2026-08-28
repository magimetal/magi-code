pub(super) fn default_file_autocomplete_respects_gitignore() -> bool {
    true
}

pub(super) fn is_true(value: &bool) -> bool {
    *value
}

pub(super) fn is_false(value: &bool) -> bool {
    !*value
}

pub(super) fn default_true() -> bool {
    true
}

pub(super) fn has_path(
    root: Option<&serde_json::Map<String, serde_json::Value>>,
    path: &[&str],
) -> bool {
    let Some(mut current) = root.and_then(|object| object.get(path[0])) else {
        return false;
    };
    for key in &path[1..] {
        let Some(next) = current.as_object().and_then(|object| object.get(*key)) else {
            return false;
        };
        current = next;
    }
    true
}
