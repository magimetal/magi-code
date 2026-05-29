# Provider Agent Guidance Customizations

- Custom providers default to `{base}/chat/completions`.
- Set `use_responses_endpoint: true` only when custom provider should target `{base}/responses`.
- Custom provider model catalog stays `{base}/models` for both endpoint modes.
- `openai-codex` transport is unchanged by custom provider endpoint mode.
