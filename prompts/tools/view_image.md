Inspect one local image with the configured vision model and return a text answer.

Use this when screenshot, diagram, UI capture, chart, or other image content matters. Provide an absolute image path and a prompt describing exactly what details to inspect.

Arguments:
- `path`: absolute path to a supported image file (`png`, `jpg`, `jpeg`, `gif`, `webp`).
- `prompt`: specific question or inspection instructions for the image.

Notes:
- Requires `tools.view_image.vision_model` in settings.
- Reads and sends image bytes to the configured vision provider.
- Returns only the model's text response.
