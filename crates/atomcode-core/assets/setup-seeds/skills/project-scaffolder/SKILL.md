---
name: scaffold
description: Generate a project scaffold based on detected tech stack. Use when
  user wants to bootstrap a new project, needs a starting template, or asks
  about project structure.
user_invocable: true
argument_hint: "[language/framework, e.g. rust, python-flask, vue3-ts]"
allowed_tools: Read, Glob, Grep, Bash, Write
---

# Project Scaffolder

Analyze the desired tech stack and generate a complete project scaffold
with recommended directory structure, config files, and build setup.

## Workflow

1. Ask the user for the project type if not specified
2. Research best practices for the chosen tech stack
3. Generate the scaffold: directory tree, configs, entry points
4. Offer to initialize git and run the first build

## Principles

- Follow community conventions for the target language/framework
- Include essential config files (tsconfig, Cargo.toml, package.json, etc.)
- Provide a `.gitignore` tailored to the tech stack
- Keep it minimal — only what's needed to start coding
