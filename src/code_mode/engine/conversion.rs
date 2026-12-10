use crate::cancellation::AgentCancellation;
use serde_json::Value;
use std::io::{self, Write};

/// Count before allocating; serialization of discovery/results cannot grow an
/// unbounded temporary string outside the JavaScript allocator.
pub(crate) fn serialized_size(
    value: &Value,
    limit: usize,
    cancellation: &AgentCancellation,
) -> anyhow::Result<usize> {
    struct Counter<'a> {
        bytes: usize,
        limit: usize,
        cancellation: &'a AgentCancellation,
    }
    impl Write for Counter<'_> {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if self.cancellation.is_canceled() {
                return Err(io::Error::other("Code Mode canceled during serialization"));
            }
            self.bytes = self.bytes.saturating_add(bytes.len());
            if self.bytes > self.limit {
                return Err(io::Error::other("Code Mode result limit exceeded"));
            }
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut counter = Counter {
        bytes: 0,
        limit,
        cancellation,
    };
    let serialized = serde_json::to_writer(&mut counter, value);
    cancellation.check()?;
    if counter.bytes > limit {
        return Err(super::ResourceLimitExceeded("result").into());
    }
    serialized?;
    Ok(counter.bytes)
}

/// Sizes one SDK result against the per-result and remaining total budgets,
/// naming the budget that failed.
pub(crate) fn checked_result_size(
    value: &Value,
    max_inner_result_bytes: usize,
    remaining_total_bytes: usize,
    cancellation: &AgentCancellation,
) -> anyhow::Result<usize> {
    let limit = max_inner_result_bytes.min(remaining_total_bytes);
    serialized_size(value, limit, cancellation).map_err(|error| {
        if error
            .downcast_ref::<super::ResourceLimitExceeded>()
            .is_none()
        {
            return error;
        }
        anyhow::Error::from(super::ResourceLimitExceeded(
            if remaining_total_bytes < max_inner_result_bytes {
                "total result bytes"
            } else {
                "inner result bytes"
            },
        ))
        .context(format!("SDK result exceeded {limit} bytes"))
    })
}

/// Conservative storage reservation for serde_json strings, vectors, map nodes,
/// and parser scratch space. Punctuation inside strings is not a container node.
pub(super) fn parse_reservation(
    text: &str,
    cancellation: &AgentCancellation,
) -> anyhow::Result<usize> {
    let mut bytes = text.len().saturating_mul(2).saturating_add(4096);
    let mut quoted = false;
    let mut escaped = false;
    for (index, byte) in text.bytes().enumerate() {
        if index % 4096 == 0 {
            cancellation.check()?;
        }
        if quoted {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                quoted = false;
            }
        } else if byte == b'"' {
            quoted = true;
        } else if matches!(byte, b'[' | b'{' | b',' | b':') {
            bytes = bytes.saturating_add(256);
        }
    }
    Ok(bytes)
}

/// Conservative charge for native JSON trees before cloning SDK projections.
pub(crate) fn value_reservation(
    value: &Value,
    cancellation: &AgentCancellation,
) -> anyhow::Result<usize> {
    cancellation.check()?;
    let mut bytes = 256usize;
    match value {
        Value::String(text) => bytes = bytes.saturating_add(text.len().saturating_mul(2)),
        Value::Array(values) => {
            for value in values {
                bytes = bytes.saturating_add(value_reservation(value, cancellation)?);
            }
        }
        Value::Object(values) => {
            for (key, value) in values {
                bytes = bytes
                    .saturating_add(key.len().saturating_mul(2))
                    .saturating_add(value_reservation(value, cancellation)?);
            }
        }
        _ => {}
    }
    Ok(bytes)
}
