use serde::{Deserialize, Serialize};
use std::fs::read_to_string;
use std::path::{Path, PathBuf};

#[derive(Deserialize, Debug)]
pub struct BuildScript {
    pub name: String,
    pub board: String,
    pub component: Vec<Component>,
    pub extra_qemu_args: Option<String>,
    pub opt_level: Option<String>,
    #[serde(skip)]
    pub path: PathBuf,
}

impl BuildScript {
    pub fn load(path: &Path) -> Result<Self, String> {
        let path = path
            .canonicalize()
            .map_err(|err| format!("Could not resolve {}: {err}", path.display()))?;
        let source = read_to_string(&path)
            .map_err(|err| format!("Could not read {}: {err}", path.display()))?;
        let mut config: Self = toml::from_str(&source)
            .map_err(|err| format!("Invalid configuration {}: {err}", path.display()))?;
        let dir = path.parent().unwrap();

        for comp in &mut config.component {
            let manifest = dir.join(&comp.manifest);

            comp.manifest = manifest.canonicalize().map_err(|err| {
                format!(
                    "Could not resolve manifest {} for {}: {err}",
                    manifest.display(),
                    comp.name
                )
            })?;
        }

        config.path = path;
        Ok(config)
    }
}

#[derive(Deserialize, Debug, Default, Serialize)]
pub struct Component {
    pub name: String,
    pub env: Option<String>,
    #[serde(skip_serializing)]
    pub manifest: PathBuf,
}
