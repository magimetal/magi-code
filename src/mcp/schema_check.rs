use jsonschema::{Draft, PatternOptions, Retrieve, Uri, Validator, error::ValidationErrorKind};
use serde_json::Value;

const MAX_SCHEMA_NODES: usize = 4096;
const MAX_SCHEMA_BYTES: usize = 32 * 1024;
const MAX_SCHEMA_DEPTH: usize = 40;
const MAX_EXPANDED_COST: usize = 512;
const MAX_CATALOG_COST: usize = 8 * 1024;
const MAX_SCHEMA_PATTERNS: usize = 8;
const MAX_PATTERN_BYTES: usize = 128;
const REGEX_COST: usize = 128;
const MAX_RESULT_NODES: usize = 128;
const MAX_RESULT_BYTES: usize = 4 * 1024;
const MAX_VALIDATION_COST: usize = 16 * 1024;

#[derive(Clone, Copy)]
pub(super) enum SchemaIssue {
    Invalid(&'static str),
    NotChecked(&'static str),
}
use SchemaIssue::{Invalid, NotChecked};

pub(super) struct CheckedSchema {
    validator: Validator,
    cost: usize,
}

impl std::fmt::Debug for CheckedSchema {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CheckedSchema")
            .field("cost", &self.cost)
            .finish_non_exhaustive()
    }
}

impl CheckedSchema {
    pub(super) fn check(&self, value: &Value) -> Option<bool> {
        let nodes = value_size(value, MAX_RESULT_NODES, MAX_RESULT_BYTES)?;
        if self.cost * nodes > MAX_VALIDATION_COST {
            return None;
        }
        Some(self.validator.is_valid(value))
    }
}

struct OfflineOnly;

impl Retrieve for OfflineOnly {
    fn retrieve(&self, _: &Uri<String>) -> Result<Value, Box<dyn std::error::Error + Send + Sync>> {
        Err("external MCP schema reference is not available offline".into())
    }
}

pub(super) struct SchemaBudget(usize);

impl Default for SchemaBudget {
    fn default() -> Self {
        Self(MAX_CATALOG_COST)
    }
}

impl SchemaBudget {
    fn spend(&mut self, cost: usize) -> Result<(), SchemaIssue> {
        if cost > self.0 {
            self.0 = 0;
            return Err(NotChecked("catalog schema work limit reached"));
        }
        self.0 -= cost;
        Ok(())
    }
}

pub(super) fn compile_schema(
    schema: &Value,
    budget: &mut SchemaBudget,
) -> Result<CheckedSchema, SchemaIssue> {
    if !schema.is_object() {
        return Err(Invalid("JSON Schema must be an object"));
    }
    let draft = match schema.get("$schema") {
        None => Draft::Draft202012,
        Some(Value::String(uri)) => Draft::from_schema_uri(uri),
        Some(_) => return Err(Invalid("invalid JSON Schema dialect declaration")),
    };
    if draft == Draft::Unknown {
        return Err(Invalid("unsupported JSON Schema dialect"));
    }
    if budget.0 == 0 {
        return Err(NotChecked("catalog schema work limit reached"));
    }
    let size_limit = MAX_SCHEMA_NODES.min(budget.0);
    let Some(nodes) = value_size(schema, size_limit, MAX_SCHEMA_BYTES) else {
        budget.spend(size_limit)?;
        return Err(NotChecked("schema exceeds local size limit"));
    };
    budget.spend(nodes)?;
    let mut walk = ExpandedCost {
        root: schema,
        draft,
        cost: 0,
        active: Vec::new(),
        budget,
        patterns: 0,
    };
    walk.visit(schema)?;
    let validator = jsonschema::options()
        .with_draft(draft)
        .with_retriever(OfflineOnly)
        .with_pattern_options(PatternOptions::regex().size_limit(64 * 1024))
        .build(schema)
        .map_err(|error| match error.kind() {
            ValidationErrorKind::Format { format } if format == "regex" => {
                NotChecked("pattern outside local regex limits")
            }
            _ => Invalid("invalid JSON Schema or unavailable external reference"),
        })?;
    Ok(CheckedSchema {
        validator,
        cost: (walk.cost + nodes + walk.patterns * REGEX_COST).max(1),
    })
}

struct ExpandedCost<'a, 'budget> {
    root: &'a Value,
    draft: Draft,
    cost: usize,
    active: Vec<&'a Value>,
    budget: &'budget mut SchemaBudget,
    patterns: usize,
}

impl<'a> ExpandedCost<'a, '_> {
    fn visit(&mut self, schema: &'a Value) -> Result<(), SchemaIssue> {
        if self
            .active
            .iter()
            .any(|ancestor| std::ptr::eq(*ancestor, schema))
        {
            return Err(NotChecked("recursive schema reference"));
        }
        if self.active.len() >= MAX_SCHEMA_DEPTH {
            return Err(NotChecked("schema exceeds local depth limit"));
        }
        let cost = 1 + schema.as_object().map_or(0, serde_json::Map::len);
        self.budget.spend(cost)?;
        self.cost += cost;
        if self.cost > MAX_EXPANDED_COST {
            return Err(NotChecked("expanded schema exceeds local work limit"));
        }
        if schema.get("$dynamicRef").is_some() || schema.get("$recursiveRef").is_some() {
            return Err(NotChecked("dynamic or recursive schema reference"));
        }
        if !std::ptr::eq(self.root, schema)
            && (schema.get(self.draft.id_keyword()).is_some() || schema.get("$schema").is_some())
        {
            return Err(NotChecked("nested schema resource or dialect"));
        }
        if let Some(pattern) = schema.get("pattern").and_then(Value::as_str) {
            self.pattern(pattern)?;
        }
        if let Some(patterns) = schema.get("patternProperties").and_then(Value::as_object) {
            for pattern in patterns.keys() {
                self.pattern(pattern)?;
            }
        }
        self.active.push(schema);
        if let Some(Value::String(reference)) = schema.get("$ref") {
            let pointer = reference
                .strip_prefix('#')
                .ok_or(Invalid("external JSON Schema reference"))?;
            if !pointer.is_empty() && (!pointer.starts_with('/') || pointer.contains('%')) {
                return Err(NotChecked(
                    "schema reference is not a simple local JSON pointer",
                ));
            }
            let referenced = self
                .root
                .pointer(pointer)
                .ok_or(Invalid("invalid local JSON Schema reference"))?;
            // Charge every visit: the validator may traverse a shared target for each use.
            self.visit(referenced)?;
        }
        for child in self.draft.subresources_of(schema) {
            self.visit(child)?;
        }
        self.active.pop();
        Ok(())
    }

    fn pattern(&mut self, pattern: &str) -> Result<(), SchemaIssue> {
        if pattern.len() > MAX_PATTERN_BYTES || self.patterns >= MAX_SCHEMA_PATTERNS {
            return Err(NotChecked("schema exceeds local pattern limits"));
        }
        self.budget.spend(REGEX_COST)?;
        self.patterns += 1;
        Ok(())
    }
}

fn value_size(root: &Value, limit: usize, byte_limit: usize) -> Option<usize> {
    let mut stack = vec![root];
    let mut remaining = limit;
    let mut bytes = byte_limit;
    while let Some(value) = stack.pop() {
        remaining = remaining.checked_sub(1)?;
        bytes = bytes.checked_sub(1)?;
        match value {
            Value::Object(object) => {
                if stack.len() + object.len() > remaining {
                    return None;
                }
                for (key, child) in object {
                    bytes = bytes.checked_sub(key.len())?;
                    stack.push(child);
                }
            }
            Value::Array(array) => {
                if stack.len() + array.len() > remaining {
                    return None;
                }
                stack.extend(array);
            }
            Value::String(text) => bytes = bytes.checked_sub(text.len())?,
            Value::Number(_) => bytes = bytes.checked_sub(25)?,
            _ => {}
        }
    }
    Some(limit - remaining)
}
