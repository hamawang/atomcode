# Image Analysis

AtomCode can analyze local image files through the `analyze_image` tool.

## Usage

```
analyze_image --file-path ./screenshot.png
analyze_image --file-path ./diagram.png --query "What does this architecture diagram show?"
```

## Constraints

- Supported formats: png, jpg, jpeg, gif, svg, webp
- Max file size: 10MB
- Paths are resolved relative to the current working directory unless absolute

## Configuration

To enable full image analysis, configure a vision-capable provider in your config file.
Without a vision model, `analyze_image` will report the image metadata but cannot describe the content.
