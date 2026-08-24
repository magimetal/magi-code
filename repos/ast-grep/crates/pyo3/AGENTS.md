<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# PYTHON BINDING KNOWLEDGE BASE

## OVERVIEW
`crates/pyo3` builds the native `ast_grep_py` Python extension with PyO3/maturin. It wraps the shared core/config/language/dynamic APIs and is unpublished as a Cargo crate.

## WHERE TO LOOK
| Task | Location |
|------|----------|
| Module exports and language registration | `src/lib.rs`, `src/py_lang.rs` |
| Python node/document API | `src/py_node.rs`, `src/range.rs` |
| Python package metadata/types | `ast_grep_py/`, `pyproject.toml` |
| Binding behavior tests | `tests/` |
| Wheel CI | `../../.github/workflows/pyo3.yml`, `../../.github/workflows/pypi.yml` | Cross-target wheel builds and publication. |

## CONVENTIONS
- The `python` Cargo feature is optional so normal workspace builds do not require Python symbols; enable it for maturin development.
- `maturin develop` installs the extension into the active virtualenv; `pytest` runs binding tests against that module.
- Tests cover traversal, rules, edits, ranges/Unicode positions, dynamic languages, registration, and invalid usage.
- Keep Python naming/conversion aligned with `.pyi` declarations and the shared NAPI/WASM node concepts where appropriate.

## ANTI-PATTERNS
- Do not run Python tests before building the development extension in the active virtualenv.
- Do not enable the feature in workspace defaults just to make a local Python test pass.
- Do not change range or Unicode position conversion without the dedicated tests.
- Do not confuse the root `ast-grep-cli` maturin package with this `ast-grep-py` binding crate.

## COMMANDS
```bash
python -m venv venv
source venv/bin/activate
pip install 'maturin[patchelf]' pytest
maturin develop
pytest
```
