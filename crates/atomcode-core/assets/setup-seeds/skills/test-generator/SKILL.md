---
name: gen-test
description: Generate test files for a module or function. Use when user says
  "write tests", "add unit tests", "test this", or wants to improve coverage.
user_invocable: true
argument_hint: "[file path or module name]"
allowed_tools: Read, Glob, Grep, Bash, Write, Edit
---

# Test Generator

Analyze the target source file and generate appropriate test cases
based on the detected testing framework (pytest, jest, cargo-test, etc.).

## Principles

1. Match the project's existing test patterns (framework, file naming, assertions)
2. Cover happy path, error cases, and edge cases
3. Use descriptive test names following the project's convention
4. Create the test file at the correct location per language conventions
5. Don't modify source code — only create/update test files

## Workflow

1. Read the target source file
2. Detect the testing framework from project config
3. Analyze function signatures and identify testable units
4. Generate tests with Arrange/Act/Assert pattern
5. Place test file at the conventional path
