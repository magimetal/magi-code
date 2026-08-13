### View Image Tool
**Tool Name**: `view_image`
**Tool Description**: Inspect one local image and return a text answer about the image
**Tool Arguments**:
- `path`: required, string, extensions: `png`, `jpg`, `jpeg`, `gif`, `webp`, must be absolute; outside-cwd paths follow `tools.view_image.absolute_paths`
- `prompt`: required, string, exact and detailed prompt describing exactly what details to inspect
