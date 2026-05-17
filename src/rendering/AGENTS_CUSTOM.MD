# src/rendering Boundary Guidance

- Rendering is presentation-only: project visible text into styled/diff/markup lines without changing runtime state or provider/session semantics.
- Do not leak hidden reasoning, secrets, auth material, account ids, or unsanitized control sequences through highlighted or markdown-rendered output.
- Keep syntax highlighting, diff classification, and markdown/markup behavior deterministic and unit-testable.
- Prefer small formatting helpers inside the existing rendering modules; do not introduce a new rendering architecture without source evidence.
- User-visible rendering changes require matching tests and README updates when they alter documented CLI behavior.
