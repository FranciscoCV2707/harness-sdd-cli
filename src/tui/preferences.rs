use crate::project::Project;
use anyhow::{ensure, Result};
use ratatui::style::Color;
use serde_json::{json, Value};
use std::{fs, io::Write, path::PathBuf};

/// Only UI choices are restored. Trust and live monitors always require opt-in.
pub(super) struct Settings {
    pub split: u16,
    pub sidebar: bool,
    pub alphabetical: bool,
    pub theme: usize,
    pub keys: Value,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            split: 41,
            sidebar: true,
            alphabetical: false,
            theme: 0,
            keys: json!({}),
        }
    }
}
impl Settings {
    fn path(p: &Project) -> Result<PathBuf> {
        Ok(crate::journal::directory(p)?.join("tui.json"))
    }
    pub fn read(p: &Project) -> Result<Self> {
        let file = Self::path(p)?;
        if !file.try_exists()? {
            return Ok(Self::default());
        }
        let meta = fs::symlink_metadata(&file)?;
        ensure!(
            meta.is_file() && meta.len() <= 8192,
            "Preferencias de panel inválidas"
        );
        let v: Value = serde_json::from_slice(&fs::read(file)?)?;
        ensure!(
            v["project"] == p.description() && v["keys"].is_object(),
            "Preferencias de otro proyecto"
        );
        Ok(Self {
            split: v["split"].as_u64().unwrap_or(41).clamp(25, 70) as u16,
            sidebar: v["sidebar"] != false,
            alphabetical: v["alphabetical"] == true,
            theme: (v["theme"].as_u64().unwrap_or_default() % 3) as usize,
            keys: v["keys"].clone(),
        })
    }
    pub fn save(&self, p: &Project) -> Result<()> {
        let dest = Self::path(p)?;
        let dir = dest.parent().unwrap();
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(dir)?;
        ensure!(
            fs::symlink_metadata(dir)?.is_dir() && !dir.canonicalize()?.starts_with(&p.root),
            "Ruta de preferencias insegura"
        );
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(
            &mut tmp,
            &json!({"project":p.description(),"theme":self.theme,"split":self.split,"sidebar":self.sidebar,"alphabetical":self.alphabetical,"keys":self.keys}),
        )?;
        tmp.flush()?;
        tmp.persist(dest)?;
        Ok(())
    }
    pub fn remap(&self, key: char) -> char {
        // Only navigation, never confirmations, live consent or shell actions.
        if !key.is_ascii_uppercase() || matches!(key, 'R' | 'G' | 'P' | 'A') {
            return key;
        }
        self.keys
            .get(key.to_string())
            .and_then(Value::as_str)
            .filter(|s| s.len() == 1 && "nihfpdyuatvmzojk".contains(s))
            .and_then(|s| s.chars().next())
            .unwrap_or(key)
    }
    pub fn colors(&self) -> [Color; 3] {
        match self.theme {
            1 => [
                Color::Rgb(220, 178, 255),
                Color::Rgb(131, 224, 252),
                Color::Rgb(251, 188, 143),
            ],
            2 => [
                Color::Rgb(156, 224, 145),
                Color::Rgb(245, 212, 151),
                Color::Rgb(255, 159, 180),
            ],
            _ => [
                Color::Rgb(70, 220, 202),
                Color::Rgb(129, 180, 255),
                Color::Rgb(243, 195, 111),
            ],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aliases_never_enable_live_or_destructive_actions() {
        let settings = Settings {
            keys: json!({"N":"t","l":"q","E":"l","X":"x"}),
            ..Default::default()
        };
        assert_eq!(settings.remap('N'), 't');
        for key in ['l', 'E', 'X'] {
            assert_eq!(settings.remap(key), key);
        }
    }
}
