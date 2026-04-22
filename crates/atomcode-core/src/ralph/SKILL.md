---
name: ralph
description: "Ralph Loop: iterative PRD-driven development with cross-story learning. Use when working on complex features that can be broken into user stories."
disable-model-invocation: false
user-invocable: true
argument-hint: "[start|status|update]"
allowed-tools: read_file,glob,bash,grep,edit_file,write_file
---

# Ralph Loop - PRD-Driven Development

Ralph is an iterative development pattern where each user story is completed one at a time with cross-story learning and external verification.

## When to Use Ralph

Use Ralph when:
- Working on a complex feature that can be broken into user stories
- The feature has clear acceptance criteria
- You want to track progress across multiple iterations
- You want to learn from previous implementations

## Workflow

### 1. Start Ralph Loop

```
/ralph start --prd tasks/prd-feature.md
```

Or if you have a Markdown PRD:

Create a PRD file like:

```markdown
### US-001: Add user authentication
- [ ] Implement login form
- [ ] Add email validation
- [ ] Connect to auth API

### US-002: Add user profile page
- [ ] Create profile component
- [ ] Add avatar upload
- [ ] Implement profile API
```

### 2. Execute Stories

When Ralph is active:
- LLM will receive the current story context
- After completing a story, call `ralph_update` to record progress
- Ralph automatically injects learnings from previous stories

### 3. Track Progress

Use `ralph_status` to see:
- Completed stories
- Current story
- Pending stories
- Cross-story learnings

## Ralph Commands

- `ralph_start --prd <file>` - Start Ralph with a PRD file
- `ralph_status` - Check current progress
- `ralph_update --story <id> --passes <bool> --learnings <notes>` - Update story status

## Key Principles

1. **Each story fits in one context window** - Keep stories small
2. **External verification is authoritative** - Trust build/test results over internal reasoning
3. **Learnings are persisted** - Document patterns and pitfalls for future stories
4. **Clean context each iteration** - Start fresh but build on accumulated knowledge

## PRD Format

Ralph supports two PRD formats:

### JSON Format (recommended for automation)

```json
{
  "branch_name": "feature/user-auth",
  "user_stories": [
    {
      "id": "US-001",
      "title": "Add user authentication",
      "acceptance_criteria": [
        "Login form present",
        "Email validation works",
        "Auth API connected"
      ],
      "priority": 1,
      "passes": false
    }
  ]
}
```

### Markdown Format (human-readable)

```markdown
### US-001: Add user authentication

**Acceptance Criteria:**
- Login form present
- Email validation works
- Auth API connected

### US-002: Add user profile

**Acceptance Criteria:**
- Profile component created
- Avatar upload works
```

## Tips

- Keep acceptance criteria specific and verifiable
- Mark stories as PASS even if you had to iterate - the key is external verification
- Document unexpected patterns you discover (e.g., "This project uses Zod for validation")
- Use learnings field to note commands that worked, file locations, etc.
