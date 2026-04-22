//! Phase 2 tests — unified prompt + subtask driver.

use atomcode_core::config::prompt_sections::build_rules;
use atomcode_core::agent::subtask_driver::SubtaskDriver;

// ═══════════════════════════════════════════════════════════════
// 1. Unified prompt — minimal but complete
// ═══════════════════════════════════════════════════════════════

#[test]
fn unified_prompt_has_all_sections() {
    let prompt = build_rules();
    assert!(prompt.contains("WORKFLOW"), "Must have workflow section");
    assert!(prompt.contains("TOOLS"), "Must have tool guide");
    assert!(prompt.contains("DOING TASKS"), "Must have doing tasks section");
    assert!(prompt.contains("RISKY ACTIONS"), "Must have risky actions section");
    assert!(prompt.contains("OUTPUT"), "Must have output section");
    assert!(prompt.contains("CONTEXT"), "Must have context section");
}

#[test]
fn unified_prompt_has_key_guidance() {
    let prompt = build_rules();
    assert!(prompt.contains("Prefer editing existing files over creating new ones"),
        "Must guide editing over creating");
    assert!(prompt.contains("When executing tasks"), "Must guide EXECUTE mode format");
}

#[test]
fn unified_prompt_size_reasonable() {
    let prompt = build_rules();
    let tokens = prompt.len() / 4;
    // Current prompt is ~1000-1600 tokens; keep it reasonable.
    assert!(tokens > 50, "Too short: {} tokens — rules may be missing", tokens);
    assert!(tokens < 2000, "Too long: {} tokens — consider trimming", tokens);
}

// ═══════════════════════════════════════════════════════════════
// 2. Subtask driver
// ═══════════════════════════════════════════════════════════════

#[test]
fn subtask_extracts_files_from_plan() {
    let mut driver = SubtaskDriver::new();
    driver.extract_from_plan("\u{4FEE}\u{6539} TagRebuildTaskService.java, AITagExtractionService.java \u{548C} SettingsView.vue");
    assert!(driver.active);
    assert_eq!(driver.subtasks.len(), 3);
    // Backend first
    assert!(driver.subtasks[0].file.ends_with(".java"));
    // Frontend last
    assert!(driver.subtasks[2].file.ends_with(".vue"));
}

#[test]
fn subtask_instruction_format() {
    let mut driver = SubtaskDriver::new();
    driver.extract_from_plan("\u{4FEE}\u{6539} TagService.java \u{548C} SettingsView.vue");
    let instr = driver.current_instruction().unwrap();
    assert!(instr.contains("Subtask 1/2"));
    assert!(instr.contains("ONE edit"));
}

#[test]
fn subtask_advance_and_complete() {
    let mut driver = SubtaskDriver::new();
    driver.extract_from_plan("\u{4FEE}\u{6539} A.java, B.java, C.vue");
    assert_eq!(driver.subtasks.len(), 3);
    driver.advance();
    driver.advance();
    driver.advance();
    assert!(driver.all_done());
    assert!(!driver.active);
}

#[test]
fn subtask_empty_plan() {
    let mut driver = SubtaskDriver::new();
    driver.extract_from_plan("\u{6211}\u{89C9}\u{5F97}\u{9700}\u{8981}\u{4FEE}\u{6539}\u{4E00}\u{4E9B}\u{4EE3}\u{7801}");
    assert!(!driver.active);
}
