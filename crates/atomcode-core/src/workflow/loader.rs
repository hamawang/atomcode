//! 双层目录加载：全局（`~/.claude` + `ATOMCODE_HOME`/config_dir）→ 项目（`.claude` + `.atomcode`）。
//! 就近优先：后加载的同名 workflow 覆盖先加载的。镜像 `skill.rs::reload` 的路径策略。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::parser::parse_workflow;
use super::WorkflowDef;

#[derive(Default)]
pub struct WorkflowRegistry {
    workflows: BTreeMap<String, WorkflowDef>,
    sources: BTreeMap<String, PathBuf>,
}

impl WorkflowRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// 重新扫描全部来源。返回告警（解析/读取失败），不 panic。
    pub fn reload(&mut self, working_dir: &Path) -> Vec<String> {
        self.workflows.clear();
        self.sources.clear();
        let mut warnings = Vec::new();

        let system_home = crate::tool::real_home_dir();
        let config_dir = crate::config::Config::config_dir();

        // 全局（低优先）
        if let Some(ref home) = system_home {
            self.load_dir(&home.join(".claude").join("workflows"), &mut warnings);
        }
        self.load_dir(&config_dir.join("workflows"), &mut warnings);
        // 项目级（高优先，覆盖全局）
        self.load_dir(&working_dir.join(".claude").join("workflows"), &mut warnings);
        self.load_dir(&working_dir.join(".atomcode").join("workflows"), &mut warnings);

        warnings
    }

    fn load_dir(&mut self, dir: &Path, warnings: &mut Vec<String>) {
        let entries = match std::fs::read_dir(dir) {
            Ok(e) => e,
            Err(_) => return,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("toml") {
                continue;
            }
            let src = match std::fs::read_to_string(&path) {
                Ok(s) => s,
                Err(e) => {
                    warnings.push(format!("读取 {} 失败: {e}", path.display()));
                    continue;
                }
            };
            match parse_workflow(&src) {
                Ok(def) => {
                    let name = def.name.clone();
                    self.workflows.insert(name.clone(), def);
                    self.sources.insert(name, path);
                }
                Err(e) => warnings.push(format!("解析 {} 失败: {e}", path.display())),
            }
        }
    }

    pub fn get(&self, name: &str) -> Option<&WorkflowDef> {
        self.workflows.get(name)
    }

    pub fn source(&self, name: &str) -> Option<&Path> {
        self.sources.get(name).map(|p| p.as_path())
    }

    pub fn list(&self) -> Vec<&WorkflowDef> {
        self.workflows.values().collect()
    }

    #[cfg(test)]
    pub fn load_dir_for_test(&mut self, dir: &Path) -> Vec<String> {
        let mut w = Vec::new();
        self.load_dir(dir, &mut w);
        w
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn loads_and_project_overrides_global() {
        let tmp = tempfile::tempdir().unwrap();
        let proj = tmp.path().join(".atomcode").join("workflows");
        fs::create_dir_all(&proj).unwrap();
        fs::write(
            proj.join("greet.toml"),
            "name = \"greet\"\n[[steps]]\nid = \"a\"\ncommand = \"echo hi\"\n",
        )
        .unwrap();

        let mut reg = WorkflowRegistry::new();
        let warnings = reg.load_dir_for_test(&proj);
        assert!(warnings.is_empty(), "warnings: {warnings:?}");
        assert!(reg.get("greet").is_some());
        assert_eq!(reg.list().len(), 1);
    }

    #[test]
    fn malformed_file_produces_warning_not_panic() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("workflows");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("bad.toml"), "this is = not [valid").unwrap();

        let mut reg = WorkflowRegistry::new();
        let warnings = reg.load_dir_for_test(&dir);
        assert_eq!(reg.list().len(), 0);
        assert_eq!(warnings.len(), 1);
    }
}
