# listen_audio (experimental)

The built-in tool sends one authorized project-local WAV or MP3 and a question to an audio-capable model. The main agent receives a text review, not raw audio. This does not change MCP redaction. No microphone, automatic capture, or video analysis.

## Setup

Build with `cargo build --locked --bin magi-code`. Start the resulting binary from the project directory. If embedded, the host must launch this build and inherit the environment. Leave `MC_AUDIO_PROVIDER` unset to disable. Restart after changes.

For a ChatGPT subscription, sign in with `/login openai-codex` in Magi Code and set `$env:MC_AUDIO_PROVIDER='openai-codex'` before launching. This uses the existing Magi Code OAuth store and the Codex Responses endpoint with `gpt-6.3-astra`, `store:false`, and an inline audio data URL. It consumes Codex usage, requires access to that model, and never falls back to API billing. No separate API key, model or port setting is needed. Enabling allows authorized workspace recordings to be sent to OpenAI without individual confirmation.

Optional live check: with that provider selected, set `$env:MC_AUDIO_LIVE_TEST='1'` and run `cargo test --locked --lib live_subscription_probe -- --ignored --nocapture`. By default it sends a three-beep calibration clip. For a blind review of a real file, set `MC_AUDIO_TEST_ROOT` to its workspace and `MC_AUDIO_TEST_CLIP` to the relative file path; only the audio and question are sent, not its filename. Clear the test variables afterwards.

For a trusted audio server on this machine, set the following in PowerShell (replace the port and model with those of your server):

```powershell
$env:MC_AUDIO_PROVIDER='local'
$env:MC_AUDIO_PORT='8080'
$env:MC_AUDIO_MODEL='your-audio-model'
```

This targets `http://127.0.0.1:PORT/v1/chat/completions` without authorization. The server must handle `input_audio` content with base64 WAV/MP3, `max_completion_tokens`, and return text in `choices[0].message.content`. A text-only endpoint is insufficient.

For OpenAI, set `MC_AUDIO_PROVIDER=openai`, `MC_AUDIO_MODEL=gpt-audio` (or another compatible audio model), and inject `MC_AUDIO_API_KEY` through your secret manager. This sends recordings and prompts to `https://api.openai.com/v1/chat/completions` and can incur API charges. No Codex subscription credentials are used. Use a restricted key, never place secrets in the project or prompts. Enabling permits agent requests without a separate per-clip confirmation. Use only in a trusted workspace with authorized clips. Ordinary shell tools may inherit environment variables.

## Examples

```json
{"intent":"Check Foley without priming the reviewer","path":"impact.wav","prompt":"Identify the sound and likely materials. Describe its attack, decay and any unnatural cutoff. Flag uncertainty."}
```

For sync, pass a recording of the actual effects bus from the same time origin as the visual timeline. Example prompt: `The gate starts dropping at 400 ms and meets stone at 780 ms. Does the sound convey both events? Describe any mismatch.` Compare measured transients with frame timestamps separately. An isolated clip alone cannot establish in-game synchronization.

## Limits and tests

Regular files only, canonical working-directory confinement, 5 MiB per clip, extension and signature checks (not full decoding), 4000 prompt characters, 64 KiB provider response, 45 s timeout, no redirects. File paths, prompts and reviews can appear in session history. Cancellation cannot retract an upload already sent.

`cargo test --locked --lib listen_audio` checks file policy and local request/response transport without credentials. It does not test perception. For live validation use unlabeled recordings with known distinct events and compare independent reviews against a human listener before relying on scores.
