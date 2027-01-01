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
    if schema
        .get(draft.id_keyword())
        .and_then(Value::as_str)
        .is_some_and(|id| jsonschema::uri::from_str(id).is_err())
    {
        return Err(NotChecked("schema ID is not a valid URI reference"));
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
        has_resource_id: has_resource_id(schema, draft.id_keyword()),
        external_ref: false,
    };
    walk.visit(schema)?;
    if walk.external_ref {
        return Err(Invalid("external JSON Schema reference"));
    }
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
    has_resource_id: bool,
    external_ref: bool,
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
        self.charge(1 + schema.as_object().map_or(0, serde_json::Map::len))?;
        if !std::ptr::eq(self.root, schema)
            && (schema.get(self.draft.id_keyword()).is_some() || schema.get("$schema").is_some())
        {
            return Err(NotChecked("nested schema resource or dialect"));
        }
        self.active.push(schema);
        if let Some(object) = schema.as_object() {
            let ignores_ref_siblings = object.contains_key("$ref")
                && matches!(self.draft, Draft::Draft4 | Draft::Draft6 | Draft::Draft7);
            for (keyword, value) in object {
                // The compiler can ignore this sibling. Do not reject the entire
                // tool based on an external reference found only by our walk.
                if ignores_ref_siblings && keyword != "$ref" {
                    let earlier_external = std::mem::take(&mut self.external_ref);
                    self.keyword(keyword, value)?;
                    if self.external_ref {
                        return Err(NotChecked(
                            "external reference in an ignored schema sibling",
                        ));
                    }
                    self.external_ref = earlier_external;
                } else {
                    self.keyword(keyword, value)?;
                }
            }
        }
        self.active.pop();
        Ok(())
    }

    // Compile only the subset whose work we count. Walk schema positions,
    // not property names or annotation values.
    fn keyword(&mut self, keyword: &str, value: &'a Value) -> Result<(), SchemaIssue> {
        match keyword {
            "$schema" | "$comment" | "title" | "description" | "default" | "examples"
            | "deprecated" | "readOnly" | "writeOnly" | "$anchor" => {}
            id if id == self.draft.id_keyword() => {}
            extension if extension.starts_with("x-") => {}
            "type" | "required" | "enum" => {
                if let Some(values) = value.as_array() {
                    self.scalar_list(values)?;
                }
            }
            "minProperties" | "maxProperties" | "minItems" | "maxItems" | "minLength"
            | "maxLength" => {}
            // Composite equality, uniqueness, contains and multipleOf are outside this gate.
            "const" if small_scalar(value) => {}
            "$ref" => {
                if let Some(reference) = value.as_str() {
                    self.reference(reference)?;
                }
            }
            "pattern" => {
                if let Some(pattern) = value.as_str() {
                    self.pattern(pattern)?;
                }
            }
            "properties" | "patternProperties" | "$defs" | "definitions" => {
                if let Some(children) = value.as_object() {
                    for (name, child) in children {
                        if keyword == "patternProperties" {
                            self.pattern(name)?;
                        }
                        self.visit(child)?;
                    }
                }
            }
            "dependencies"
                if matches!(self.draft, Draft::Draft4 | Draft::Draft6 | Draft::Draft7) =>
            {
                if let Some(children) = value.as_object() {
                    for child in children.values() {
                        if let Some(names) = child.as_array() {
                            self.scalar_list(names)?;
                        } else {
                            self.visit(child)?;
                        }
                    }
                }
            }
            "prefixItems" if self.draft != Draft::Draft202012 => {
                return Err(NotChecked(
                    "prefixItems is outside the declared schema dialect",
                ));
            }
            "allOf" | "anyOf" | "oneOf" | "prefixItems" => {
                if let Some(children) = value.as_array() {
                    for child in children {
                        self.visit(child)?;
                    }
                }
            }
            "items" => {
                if let Some(children) = value.as_array() {
                    for child in children {
                        self.visit(child)?;
                    }
                } else {
                    self.visit(value)?;
                }
            }
            "additionalProperties" | "additionalItems" | "not" => self.visit(value)?,
            _ => {
                return Err(NotChecked(
                    "schema uses a keyword outside local checking limits",
                ));
            }
        }
        Ok(())
    }

    fn scalar_list(&mut self, values: &[Value]) -> Result<(), SchemaIssue> {
        if values.len() > 16 || values.iter().any(|value| !small_scalar(value)) {
            return Err(NotChecked("schema exceeds local keyword limits"));
        }
        self.charge(1 + values.len())
    }

    fn charge(&mut self, cost: usize) -> Result<(), SchemaIssue> {
        self.budget.spend(cost)?;
        self.cost += cost;
        if self.cost > MAX_EXPANDED_COST {
            return Err(NotChecked("expanded schema exceeds local work limit"));
        }
        Ok(())
    }

    fn reference(&mut self, reference: &str) -> Result<(), SchemaIssue> {
        if reference.len() > 256 {
            return Err(NotChecked("schema reference exceeds local size limit"));
        }
        let Some(pointer) = reference.strip_prefix('#') else {
            if self.has_resource_id || reqwest::Url::parse(reference).is_err() {
                return Err(NotChecked(
                    "schema reference may resolve within the document",
                ));
            }
            self.external_ref = true;
            return Ok(());
        };
        if !pointer.is_empty()
            && (!pointer.starts_with('/')
                || pointer.contains('%')
                || jsonschema::uri::from_str(reference).is_err())
        {
            return Err(NotChecked(
                "schema reference is not a simple local JSON pointer",
            ));
        }
        let referenced = self.root.pointer(pointer).ok_or(NotChecked(
            "schema reference could not be checked as a local JSON pointer",
        ))?;
        // Charge each visit because a shared target can run once per reference.
        self.visit(referenced)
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

fn small_scalar(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(_) => true,
        Value::Number(value) => value.is_i64() || value.is_u64(),
        Value::String(value) => value.len() <= 128,
        _ => false,
    }
}

// Over-approximate IDs anywhere in the already bounded document. A false
// positive can only retain an unchecked tool; it cannot initiate retrieval.
fn has_resource_id(root: &Value, keyword: &str) -> bool {
    let mut stack = vec![root];
    while let Some(value) = stack.pop() {
        match value {
            Value::Object(object) => {
                if object.contains_key(keyword) || object.contains_key("$id") {
                    return true;
                }
                stack.extend(object.values());
            }
            Value::Array(array) => stack.extend(array),
            _ => {}
        }
    }
    false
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
