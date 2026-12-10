use std::path::{Component, Path, PathBuf};

pub fn explicit_path(path: &Path) -> Result<PathBuf, String> {
    if !path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err("Укажите абсолютный путь без '..'".into());
    }
    let path: PathBuf = path.components().collect();
    if path.to_str().is_none() {
        return Err("Путь должен быть в UTF-8".into());
    }
    Ok(path)
}
