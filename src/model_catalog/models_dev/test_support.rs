use super::{ModelsDevFetchError, SharedModelsDevLookup};

impl SharedModelsDevLookup {
    pub(in crate::model_catalog) fn from_result_for_test(
        result: Result<serde_json::Value, ModelsDevFetchError>,
    ) -> Self {
        Self {
            value: result.into(),
        }
    }
}
