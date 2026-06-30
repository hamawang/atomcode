const CODEARTS_HIDDEN_MODELS: &[&str] = &["Glm-4.7-internal"];

pub static CODEARTS_DEFAULT_MODELS: &[(&str, &str)] = &[
    ("GLM-5.1", "GLM-5.1"),
    ("Glm-5-internal", "GLM-5"),
    ("deepseek-v3.2", "DeepSeek V3.2"),
];

fn codearts_model_display_name(id: &str) -> String {
    match id {
        "GLM-4.7-SFT-Harmony" => "GLM-4.7-ArkTS-SPARK".to_string(),
        other => other.to_string(),
    }
}

pub fn load_codearts_models_from_kernel_jsonc() -> Option<Vec<CodeArtsModelInfo>> {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .ok()?;
    let path = std::path::PathBuf::from(&home).join(".codeartsdoer/kernel.jsonc");
    if !path.exists() {
        return None;
    }
    let content = std::fs::read_to_string(&path).ok()?;
    let json_str: String = content
        .lines()
        .filter(|l| !l.trim().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    let data: serde_json::Value = serde_json::from_str(&json_str).ok()?;
    let models_obj = data
        .get("provider")
        .and_then(|p| p.get("inferhub-provider"))
        .and_then(|p| p.get("models"))
        .and_then(|m| m.as_object())?;
    let mut models = Vec::new();
    for (id, _val) in models_obj {
        if CODEARTS_HIDDEN_MODELS.contains(&id.as_str()) {
            continue;
        }
        models.push(CodeArtsModelInfo {
            id: id.clone(),
            name: codearts_model_display_name(id),
        });
    }
    if models.is_empty() {
        None
    } else {
        Some(models)
    }
}

pub struct CodeArtsModelInfo {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CodeArtsCredential {
    pub access_key_id: String,
    pub secret_access_key: String,
    pub security_token: String,
    pub expires_at: String,
    #[serde(default)]
    pub domain_id: String,
    #[serde(default)]
    pub user_id: String,
    #[serde(default)]
    pub user_name: String,
}

pub fn default_model() -> &'static str {
    CODEARTS_DEFAULT_MODELS[0].0
}

pub fn available_models() -> Vec<CodeArtsModelInfo> {
    load_codearts_models_from_kernel_jsonc().unwrap_or_else(|| {
        CODEARTS_DEFAULT_MODELS
            .iter()
            .map(|(id, name)| CodeArtsModelInfo {
                id: id.to_string(),
                name: name.to_string(),
            })
            .collect()
    })
}
