use std::fs;
use std::mem::DropGuard;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use unicode_ident::{is_xid_continue, is_xid_start};

use crate::files::NewFiles;

macro_rules! templates {
    ($($path:literal),+ $(,)?) => {
        &[$(($path, include_str!(concat!("../templates/", $path)))),+]
    };
}

const TEMPLATES: &[(&str, &str)] = templates![
    "Cargo.toml",
    "rust-toolchain.toml",
    ".gitattributes",
    ".gitignore",
    "build.rs",
    "src/main.rs",
    "src/lib.rs",
    "src/notes.rs",
    "README.md",
    "migrations/1_create_notes.up.sql",
    "migrations/1_create_notes.down.sql",
    "tests/api.rs",
];

const LICENSES: &[(&str, &str)] = &[
    ("LICENSE-APACHE", include_str!("../../../LICENSE-APACHE")),
    ("LICENSE-MIT", include_str!("../../../LICENSE-MIT")),
];

const RESERVED_NAMES: &[&str] = &[
    "Self",
    "_",
    "abstract",
    "as",
    "async",
    "await",
    "become",
    "box",
    "break",
    "build",
    "const",
    "continue",
    "crate",
    "deps",
    "do",
    "dyn",
    "else",
    "enum",
    "examples",
    "extern",
    "false",
    "final",
    "fn",
    "for",
    "gen",
    "if",
    "impl",
    "in",
    "incremental",
    "let",
    "loop",
    "macro",
    "match",
    "mod",
    "move",
    "mut",
    "override",
    "priv",
    "pub",
    "ref",
    "return",
    "self",
    "static",
    "struct",
    "super",
    "test",
    "trait",
    "true",
    "try",
    "type",
    "typeof",
    "unsafe",
    "unsized",
    "use",
    "virtual",
    "where",
    "while",
    "yield",
];

pub(crate) fn create(path: &Path, name: Option<&str>, framework: Option<&Path>) -> Result<()> {
    let directory_name = path
        .file_name()
        .context("provide a new project directory")?;
    let name = match name {
        Some(name) => name,
        None => directory_name
            .to_str()
            .context("provide a UTF-8 Cargo package name with --name")?,
    };
    validate_name(name)?;

    let crate_name = format!("{}_app", name.replace('-', "_"));
    let workspace = framework.unwrap_or(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")));
    let framework_root = dunce::canonicalize(workspace).with_context(|| {
        format!(
            "could not locate the Ruxt workspace at {}; use --framework-path to select a checkout",
            workspace.display()
        )
    })?;
    let ruxt_path = dependency_path(&framework_root, "ruxt")?;
    let ruxt_db_path = dependency_path(&framework_root, "ruxt-db")?;

    let variables = [
        ("project_name", name),
        ("crate_name", &crate_name),
        ("ruxt_dependency_path", &ruxt_path),
        ("ruxt_db_dependency_path", &ruxt_db_path),
    ];

    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)
            .with_context(|| format!("could not create parent directory {}", parent.display()))?;
    }

    let mut files = NewFiles::begin();
    files.create_dir(path.to_path_buf())?;
    for directory in ["src", "migrations", "tests"] {
        files.create_dir(path.join(directory))?;
    }
    for (name, template) in TEMPLATES {
        files.write(path.join(name), &render(template, &variables))?;
    }
    for (name, text) in LICENSES {
        files.write(path.join(name), text)?;
    }
    DropGuard::dismiss(files);
    Ok(())
}

fn validate_name(name: &str) -> Result<()> {
    let mut characters = name.chars();
    ensure!(
        characters
            .next()
            .is_some_and(|first| first == '_' || is_xid_start(first))
            && characters.all(|character| character == '-' || is_xid_continue(character)),
        "invalid Cargo package name {name:?}; start with a letter or underscore and use only identifier characters or hyphens"
    );
    ensure!(
        !RESERVED_NAMES.contains(&name) && !(cfg!(windows) && is_windows_device_name(name)),
        "Cargo package name {name:?} is reserved; choose another name with --name"
    );
    Ok(())
}

fn is_windows_device_name(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    matches!(name.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || name
            .strip_prefix("COM")
            .or_else(|| name.strip_prefix("LPT"))
            .is_some_and(|number| {
                matches!(
                    number,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
}

fn dependency_path(workspace: &Path, name: &str) -> Result<String> {
    let path = workspace.join("crates").join(name);
    ensure!(
        path.join("Cargo.toml").is_file(),
        "could not find {name} in {}; pass a Ruxt checkout with --framework-path",
        workspace.display()
    );
    let path = dunce::canonicalize(&path)
        .with_context(|| format!("could not resolve dependency path {}", path.display()))?;
    let path = path
        .to_str()
        .context("dependency path is not representable as UTF-8")?;
    // JSON's string escapes are also valid in TOML. TOML additionally requires escaping DEL.
    Ok(serde_json::to_string(path)?.replace('\u{7f}', "\\u007F"))
}

fn render(mut template: &str, variables: &[(&str, &str)]) -> String {
    let mut rendered = String::new();
    while let Some((before, after_open)) = template.split_once("{{") {
        rendered.push_str(before);
        if let Some((key, after_close)) = after_open.split_once("}}")
            && let Some((_, value)) = variables.iter().find(|(name, _)| *name == key)
        {
            rendered.push_str(value);
            template = after_close;
        } else {
            rendered.push_str("{{");
            template = after_open;
        }
    }
    rendered.push_str(template);
    rendered
}
