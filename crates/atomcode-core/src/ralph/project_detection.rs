use std::path::PathBuf;

pub fn detect_project_build_command(working_dir: &PathBuf) -> Option<(String, String)> {
    let markers: &[(&str, &str, &str)] = &[
        ("pnpm-lock.yaml", "pnpm", "pnpm build"),
        ("yarn.lock", "yarn", "yarn build"),
        ("package.json", "npm", "npm run build"),
        ("Cargo.toml", "cargo", "cargo build"),
        ("go.mod", "go", "go build ./..."),
        ("pom.xml", "maven", "mvn compile -q"),
        ("build.gradle", "gradle", "gradle build"),
        ("pyproject.toml", "python", "python -m py_compile ."),
        ("requirements.txt", "python", "python -m py_compile ."),
    ];

    for (marker, _tool_name, cmd) in markers {
        if working_dir.join(marker).exists() {
            return Some((marker.to_string(), cmd.to_string()));
        }
    }

    None
}

pub fn detect_file_type(path: &str) -> Option<&'static str> {
    let path = path.to_lowercase();
    if path.ends_with(".vue")
        || path.ends_with(".jsx")
        || path.ends_with(".tsx")
        || path.ends_with(".ts")
        || path.ends_with(".js")
    {
        Some("javascript/typescript")
    } else if path.ends_with(".rs") {
        Some("rust")
    } else if path.ends_with(".py") {
        Some("python")
    } else if path.ends_with(".go") {
        Some("go")
    } else if path.ends_with(".java") {
        Some("java")
    } else {
        None
    }
}
