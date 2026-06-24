use std::path::Path;

use eval_core::RunMeta;

pub(crate) fn apply_upload_config(
    meta: RunMeta,
    upload_project_id: Option<&str>,
    label: &str,
    cases_dir: &Path,
) -> RunMeta {
    apply_upload_config_with_key(
        meta,
        upload_project_id,
        label,
        cases_dir,
        std::env::var("EVALFORGE_API_KEY").ok(),
    )
}

fn apply_upload_config_with_key(
    meta: RunMeta,
    upload_project_id: Option<&str>,
    label: &str,
    cases_dir: &Path,
    api_key: Option<String>,
) -> RunMeta {
    match (
        upload_project_id,
        api_key.filter(|key| !key.trim().is_empty()),
    ) {
        (Some(project_id), Some(api_key)) => meta
            .upload_to(project_id, api_key)
            .upload_model(label.to_owned())
            .upload_cases_dir(cases_dir.to_string_lossy().into_owned()),
        (Some(_), None) => {
            eprintln!("warning: EVALFORGE_API_KEY not set (or empty); upload disabled");
            meta
        }
        (None, _) => meta,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_upload_disabled_when_project_id_is_absent() {
        let meta = apply_upload_config(
            RunMeta::new(0.0, "backend", "system"),
            None,
            "model",
            Path::new("cases/read"),
        );

        assert!(meta.upload.is_none());
    }

    #[test]
    fn enables_upload_when_project_id_and_key_are_present() {
        let meta = apply_upload_config_with_key(
            RunMeta::new(0.0, "backend", "system"),
            Some("00000000-0000-0000-0000-000000000000"),
            "provider/model",
            Path::new("cases/read"),
            Some("sk-eval-test".to_owned()),
        );

        let upload = meta.upload.expect("upload config");
        assert_eq!(upload.project_id, "00000000-0000-0000-0000-000000000000");
        assert_eq!(upload.api_key, "sk-eval-test");
        assert_eq!(upload.model, "provider/model");
        assert_eq!(upload.cases_dir, "cases/read");
    }
}
