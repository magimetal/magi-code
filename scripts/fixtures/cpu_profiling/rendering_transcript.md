# Synthetic profiling transcript

This fixture is synthetic maintainer data for CPU rendering profiling. It contains markdown, code, diff, lists, and repeated text. It is not copied from a real user session.

## Checklist

- Render headings and list markers.
- Render inline `code` spans without changing runtime state.
- Render enough text to exercise wrapping and transcript cache behavior.

```rust
fn synthetic_hot_path(input: &str) -> usize {
    input
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(str::len)
        .sum()
}
```

```diff
diff --git a/src/example.rs b/src/example.rs
--- a/src/example.rs
+++ b/src/example.rs
@@ -1,4 +1,4 @@
-old synthetic line
+new synthetic line
 context line
```

> Synthetic blockquote used to exercise markdown projection.

Paragraph alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigma tau upsilon phi chi psi omega.
Paragraph repeated for wrapping: alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigma tau upsilon phi chi psi omega.
Paragraph repeated for wrapping: alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigma tau upsilon phi chi psi omega.
Paragraph repeated for wrapping: alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigma tau upsilon phi chi psi omega.
