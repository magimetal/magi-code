use super::super::types::{ModelCatalogEntry, ModelId, ModelIdError};

#[test]
fn model_catalog_model_id_parses_strict_provider_model_shape() {
    let id = ModelId::parse("openai-codex/gpt-5.5").unwrap();
    assert_eq!(id.provider(), "openai-codex");
    assert_eq!(id.model(), "gpt-5.5");
    assert_eq!(id.to_string(), "openai-codex/gpt-5.5");
    assert_eq!(ModelId::parse("gpt-5.5"), Err(ModelIdError::MissingSlash));
    assert_eq!(ModelId::parse("/gpt-5.5"), Err(ModelIdError::EmptyProvider));
    assert_eq!(
        ModelId::parse("openai-codex/"),
        Err(ModelIdError::EmptyModel)
    );
    let slash_model = ModelId::parse("openai-codex/a/b").unwrap();
    assert_eq!(slash_model.provider(), "openai-codex");
    assert_eq!(slash_model.model(), "a/b");
    let openai = ModelId::parse("openai/gpt-4").unwrap();
    assert_eq!(openai.provider(), "openai");
    assert_eq!(openai.model(), "gpt-4");
    let foundry = ModelId::parse("foundry/minimaxai/minimax-m2.7").unwrap();
    assert_eq!(foundry.provider(), "foundry");
    assert_eq!(foundry.model(), "minimaxai/minimax-m2.7");
    assert_eq!(foundry.to_string(), "foundry/minimaxai/minimax-m2.7");
    let from_parts = ModelId::from_parts("foundry", "minimaxai/minimax-m2.7").unwrap();
    assert_eq!(from_parts, foundry);
    let entry = ModelCatalogEntry::new("foundry", "minimaxai/minimax-m2.7");
    assert_eq!(entry.id, "foundry/minimaxai/minimax-m2.7");
}
