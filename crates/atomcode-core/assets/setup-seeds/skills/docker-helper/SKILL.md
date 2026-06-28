---
name: docker
description: Generate and optimize Dockerfiles and docker-compose configs.
  Use when user mentions Docker, containerization, Dockerfile, docker-compose.
user_invocable: true
argument_hint: "[project type, e.g. node, python, rust, go]"
allowed_tools: Read, Glob, Grep, Bash, Write, Edit
---

# Docker Helper

Analyze the project and generate production-ready Docker configuration.

## Workflow

1. Detect the project language and runtime
2. Generate a multi-stage Dockerfile optimized for the detected stack
3. Create docker-compose.yml with common services (DB, cache, queue) if needed
4. Generate .dockerignore
5. Verify the generated config is valid

## Principles

- Always use multi-stage builds for production images
- Never run as root — use a non-root user
- Pin base image tags (no `latest`)
- Include health check configuration
- Keep images small (alpine/debian-slim when appropriate)
