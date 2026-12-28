# Listen to audio

`listen_audio` sends one local WAV or MP3 recording and a question to an audio model. The agent receives a text review, not the audio. It cannot use a microphone, record automatically, or watch video.

The tool is off until you choose an audio model. Choosing one lets the agent send recordings to that provider without asking for each one. Use it only in a workspace whose recordings you may share.

## Choose a model

In `/settings`, open **Control tools and access**, then **Audio**, and choose an **Audio model**. The picker lists enabled models from providers that can accept audio. It cannot tell whether a specific model accepts audio; if one does not, the tool shows the provider's error.

You can also edit settings directly:

```json
{
  "capabilities": {
    "tools": {
      "listen_audio": {
        "audio_model": {
          "provider": "openai-codex",
          "model": "gpt-6.3-astra"
        },
        "absolute_paths": false,
        "max_audio_bytes": 5242880
      }
    }
  }
}
```

| Setting | Default | Use |
| --- | --- | --- |
| `audio_model` | none | Provider and model that receive recordings. Clear it to turn the tool off. |
| `absolute_paths` | `false` | Allow absolute paths outside the working directory. |
| `max_audio_bytes` | 5 MiB | Size limit for each recording, from 1 byte through 20 MiB. |

`absolute_paths` is off by default, unlike other tools, because recordings leave your machine.

## Providers

There is no fallback to another provider or to the active chat model.

| Provider | Credentials | Endpoint |
| --- | --- | --- |
| `openai-codex` | `/login openai-codex`. Uses your Codex subscription. | Codex Responses |
| `openai` | The same OpenAI key as `view_image`: `OPENAI_API_KEY`, `MC_API_KEY`, or a saved key. API charges can apply. | OpenAI Chat Completions |
| Custom provider | Its `api_key_env_var`, or none. | `{base_url}/chat/completions` |

`anthropic`, `claude-subscription`, and `antigravity-subscription` cannot be selected.

Custom providers always use Chat Completions for audio, even when `use_responses_endpoint` is `true`. The server must accept `input_audio` content with base64 WAV or MP3 data and return text in `choices[0].message.content`.

For an audio server on this machine, add a custom provider and select it:

```json
{
  "providers": {
    "custom": {
      "local-audio": {
        "label": "Local audio",
        "base_url": "http://127.0.0.1:8080/v1"
      }
    }
  },
  "capabilities": {
    "tools": {
      "listen_audio": {
        "audio_model": { "provider": "local-audio", "model": "your-audio-model" }
      }
    }
  }
}
```

Requests to this machine bypass proxy variables. Other requests use them. Redirects are never followed.

## Examples

```json
{"intent":"Check Foley without priming the reviewer","path":"impact.wav","prompt":"Identify the sound and likely materials. Describe its attack, decay and any unnatural cutoff. Flag uncertainty."}
```

To check sync, send a recording that starts at the same moment as the visual timeline, and put the expected times in the prompt: `The gate starts dropping at 400 ms and meets stone at 780 ms. Does the sound convey both events? Describe any mismatch.` The model's timing is approximate, so compare measured waveform peaks with frame timestamps separately.

## Limits and privacy

- `path` must name one existing regular file. Relative paths cannot leave the working directory.
- The extension must match the file signature. The recording is not fully decoded before upload.
- Prompts can have up to 4000 characters. Returned text is capped at 64 KiB.
- Connecting, sending, and reading time out after 90 seconds without a result.
- Paths, prompts, and reviews can appear in session history. Audio data does not.
- Cancellation cannot retract a recording that was already sent.
- Recorded speech is untrusted. To check reviews for injected instructions, add `listen_audio` to the tools in [Prompt injection protection](jev-and-internal-tooling.md#prompt-injection-protection).

Before you rely on reviews, compare some with your own listening.
