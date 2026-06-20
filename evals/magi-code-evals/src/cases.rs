use std::path::{Path, PathBuf};

use eval_core::{EvalCase, EvalError, Expectation, load_cases};

pub type MagiCodeEvalCase = EvalCase<(), Expectation>;

pub fn load_eval_cases(dir: impl AsRef<Path>) -> Result<Vec<MagiCodeEvalCase>, EvalError> {
    load_cases(dir.as_ref())
}

pub fn default_cases_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("cases/read")
}
