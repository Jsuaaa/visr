//! Writing the appearance panel's changes: the theme file, `config.toml` and the wallpaper copy.
//! Plain functions over paths, run off the UI thread.

use std::fmt::Display;
use std::path::{Path, PathBuf};

use config::{Config, ThemeChoice, Wallpaper};
use theme::Theme;

/// Changes made in memory that are not in a file yet. Kept together so a slider moved right after
/// a color still writes both.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Pending {
  /// A style picked from the list.
  pub(super) choice: Option<ThemeChoice>,
  /// The active theme as edited; written to a panel-owned file.
  pub(super) theme: Option<Theme>,
  /// The wallpaper table as it should be, `Some(None)` for removed.
  pub(super) wallpaper: Option<Option<Wallpaper>>,
}

impl Pending {
  pub(super) fn is_empty(&self) -> bool {
    *self == Self::default()
  }

  /// Puts the unwritten changes on top of `config` as just read from disk, so a reload never
  /// shows the older file over what the person has done since.
  pub(super) fn overlay_config(&self, config: &mut Config) {
    if let Some(choice) = &self.choice {
      config.theme = choice.clone();
    }
    if let Some(wallpaper) = &self.wallpaper {
      config.wallpaper = wallpaper.clone();
    }
  }

  /// Takes back changes whose write failed, so the next write retries them. What was edited since
  /// wins: a style pick and edited colors replace each other, so `failed`'s are kept only when
  /// neither was touched again.
  pub(super) fn restore(&mut self, failed: Pending) {
    if self.choice.is_none() && self.theme.is_none() {
      self.choice = failed.choice;
      self.theme = failed.theme;
    }
    if self.wallpaper.is_none() {
      self.wallpaper = failed.wallpaper;
    }
  }

  /// The theme to show: the unwritten edit when there is one, else `loaded` from disk.
  pub(super) fn overlay_theme(&self, loaded: Theme) -> Theme {
    self.theme.clone().unwrap_or(loaded)
  }
}

/// Saves `pending`. Colors go to the active theme's file when the panel wrote it, else to a new
/// `custom` theme that `config.toml` then names; a style pick and the wallpaper go to
/// `config.toml`. Returns the theme `config.toml` now names when it was the panel that chose it.
pub(super) fn write(
  pending: &Pending,
  active: &ThemeChoice,
  config_path: &Path,
  themes_dir: &Path,
) -> Result<Option<ThemeChoice>, String> {
  let mut text = match std::fs::read_to_string(config_path) {
    Ok(text) => text,
    Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
    Err(error) => return Err(save_failure(config_path, error)),
  };
  let before = text.clone();
  let mut chosen = None;
  if let Some(theme) = &pending.theme {
    let name = edited_theme_name(active, themes_dir);
    save(
      &themes_dir.join(format!("{name}.toml")),
      &theme::to_toml(theme, &name),
    )?;
    let choice = ThemeChoice::Named(name);
    if *active != choice {
      text = config::set_theme(&text, &choice).map_err(|error| save_failure(config_path, error))?;
      chosen = Some(choice);
    }
  } else if let Some(choice) = &pending.choice {
    text = config::set_theme(&text, choice).map_err(|error| save_failure(config_path, error))?;
  }
  if let Some(wallpaper) = &pending.wallpaper {
    text = config::set_wallpaper(&text, wallpaper.as_ref())
      .map_err(|error| save_failure(config_path, error))?;
  }
  if text != before {
    save(config_path, &text)?;
  }
  Ok(chosen)
}

/// The theme file colors are written to: the active theme's when the panel wrote it, else a new
/// copy named `custom` (see `custom_theme_name`).
fn edited_theme_name(active: &ThemeChoice, themes_dir: &Path) -> String {
  if let ThemeChoice::Named(name) = active
    && !name.is_empty()
    && !name.contains(['/', '\\'])
    && !name.contains("..")
    && std::fs::read_to_string(themes_dir.join(format!("{name}.toml")))
      .is_ok_and(|text| theme::is_panel_owned(&text))
  {
    return name.clone();
  }
  custom_theme_name(themes_dir)
}

/// The first of `custom`, `custom_2`, `custom_3`... with no file yet. A new copy never replaces an
/// earlier palette, whether the person wrote it or the panel did.
fn custom_theme_name(themes_dir: &Path) -> String {
  let mut number = 1;
  loop {
    let name = match number {
      1 => "custom".to_string(),
      _ => format!("custom_{number}"),
    };
    if !themes_dir.join(format!("{name}.toml")).exists() {
      return name;
    }
    number += 1;
  }
}

/// The name a chosen image gets in the wallpapers folder: its own name and extension with the
/// time added, so choosing two files with one name keeps both.
pub(super) fn copied_wallpaper_name(source: &Path, unix_seconds: u64) -> String {
  let stem = source
    .file_stem()
    .and_then(|stem| stem.to_str())
    .unwrap_or("wallpaper");
  match source.extension().and_then(|extension| extension.to_str()) {
    Some(extension) => format!("{stem}-{unix_seconds}.{extension}"),
    None => format!("{stem}-{unix_seconds}"),
  }
}

pub(super) fn copy_image(source: &Path, destination: &Path) -> Result<(), String> {
  let copy = || -> std::io::Result<()> {
    if let Some(folder) = destination.parent() {
      std::fs::create_dir_all(folder)?;
    }
    std::fs::copy(source, destination).map(|_| ())
  };
  copy().map_err(|error| save_failure(destination, error))
}

/// Writes `text` to a sibling file and moves it into place (at the target of a symlink), so the config watcher and a theme
/// reload never read half a file.
fn save(path: &Path, text: &str) -> Result<(), String> {
  // A symlinked file (a dotfiles repo) is written through, not replaced by a regular file.
  let path = &std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
  let write = || -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
      std::fs::create_dir_all(folder)?;
    }
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".tmp");
    let temporary = PathBuf::from(temporary);
    std::fs::write(&temporary, text)?;
    std::fs::rename(&temporary, path)
  };
  write().map_err(|error| save_failure(path, error))
}

fn save_failure(file: &Path, why: impl Display) -> String {
  format!(
    "Couldn't save {}: {}.",
    file.display(),
    why.to_string().trim_end()
  )
}

#[cfg(test)]
mod tests {
  use config::Config;
  use theme::Rgba;

  use super::super::appearance::Role;
  use super::*;

  fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("visr-appearance-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("make the temp folder");
    dir
  }

  fn edited_theme() -> Theme {
    let mut theme = theme::default_theme(theme::Appearance::Dark).theme;
    Role::Text.set(
      &mut theme,
      Rgba {
        r: 1,
        g: 2,
        b: 3,
        a: 255,
      },
    );
    theme
  }

  #[test]
  fn custom_theme_name_skips_every_existing_file() {
    let dir = temp_dir("custom-name");
    assert_eq!(custom_theme_name(&dir), "custom");
    std::fs::write(dir.join("custom.toml"), "[meta]\nname = \"mine\"\n").expect("write");
    assert_eq!(custom_theme_name(&dir), "custom_2");
    std::fs::write(
      dir.join("custom_2.toml"),
      format!("{}\n", theme::PANEL_HEADER),
    )
    .expect("write");
    assert_eq!(custom_theme_name(&dir), "custom_3");
    let _ = std::fs::remove_dir_all(&dir);
  }

  #[test]
  fn editing_from_another_style_keeps_the_earlier_custom_palette() {
    let dir = temp_dir("write-keeps-custom");
    let (config, themes) = (dir.join("config.toml"), dir.join("themes"));
    std::fs::create_dir_all(&themes).expect("folder");
    let earlier = format!("{}\n[meta]\nname = \"custom\"\n", theme::PANEL_HEADER);
    std::fs::write(themes.join("custom.toml"), &earlier).expect("write");
    let pending = Pending {
      theme: Some(edited_theme()),
      ..Pending::default()
    };
    let active = ThemeChoice::Named("midnight".into());
    let chosen = write(&pending, &active, &config, &themes);
    assert_eq!(chosen, Ok(Some(ThemeChoice::Named("custom_2".into()))));
    assert_eq!(
      std::fs::read_to_string(themes.join("custom.toml")).expect("kept"),
      earlier
    );
    let _ = std::fs::remove_dir_all(&dir);
  }

  #[test]
  fn a_reload_keeps_what_is_not_written_yet() {
    let mut loaded = Config::defaults();
    let wallpaper = Wallpaper {
      image: PathBuf::from("/a.jpg"),
      dim: 0.5,
      blur: false,
      behind_sidebar: true,
    };
    loaded.wallpaper = Some(wallpaper.clone());
    let none = Pending::default();
    let mut config = loaded.clone();
    none.overlay_config(&mut config);
    assert_eq!(config, loaded);

    let edited = Wallpaper {
      dim: 0.9,
      ..wallpaper
    };
    let pending = Pending {
      choice: Some(ThemeChoice::Named("ember".into())),
      wallpaper: Some(Some(edited.clone())),
      ..Pending::default()
    };
    pending.overlay_config(&mut config);
    assert_eq!(config.theme, ThemeChoice::Named("ember".into()));
    assert_eq!(config.wallpaper, Some(edited));
    let removed = Pending {
      wallpaper: Some(None),
      ..Pending::default()
    };
    removed.overlay_config(&mut config);
    assert_eq!(config.wallpaper, None);

    let disk = theme::default_theme(theme::Appearance::Light).theme;
    assert_eq!(none.overlay_theme(disk.clone()), disk);
    let pending = Pending {
      theme: Some(edited_theme()),
      ..Pending::default()
    };
    assert_eq!(pending.overlay_theme(disk), edited_theme());
  }

  #[test]
  fn copied_wallpaper_name_keeps_the_extension() {
    assert_eq!(
      copied_wallpaper_name(Path::new("/x/Sea View.JPG"), 1700000000),
      "Sea View-1700000000.JPG"
    );
    assert_eq!(copied_wallpaper_name(Path::new("/x/noext"), 5), "noext-5");
  }

  #[test]
  fn editing_colors_while_following_the_system_makes_a_custom_theme() {
    let dir = temp_dir("write-custom");
    let (config, themes) = (dir.join("config.toml"), dir.join("themes"));
    std::fs::write(&config, "# my settings\n[font]\nsize = 13.0\n").expect("write");
    let pending = Pending {
      theme: Some(edited_theme()),
      ..Pending::default()
    };
    let chosen = write(&pending, &ThemeChoice::System, &config, &themes).expect("saves");
    assert_eq!(chosen, Some(ThemeChoice::Named("custom".into())));
    let file = std::fs::read_to_string(themes.join("custom.toml")).expect("theme file");
    assert!(theme::is_panel_owned(&file));
    assert_eq!(theme::parse(&file).expect("parses").theme, edited_theme());
    let text = std::fs::read_to_string(&config).expect("config");
    assert!(
      text.contains("# my settings\n[font]\nsize = 13.0\n"),
      "{text}"
    );
    assert!(text.contains("theme = \"custom\""), "{text}");

    // Active now, the file is written again and `config.toml` stays as it is.
    let again = write(&pending, &chosen.expect("chosen"), &config, &themes).expect("saves");
    assert_eq!(again, None);
    assert_eq!(std::fs::read_to_string(&config).expect("config"), text);
    let _ = std::fs::remove_dir_all(&dir);
  }

  #[test]
  fn a_hand_written_custom_theme_is_never_overwritten() {
    let dir = temp_dir("write-hand-written");
    let (config, themes) = (dir.join("config.toml"), dir.join("themes"));
    std::fs::create_dir_all(&themes).expect("folder");
    std::fs::write(themes.join("custom.toml"), "# mine\n").expect("write");
    let pending = Pending {
      theme: Some(edited_theme()),
      ..Pending::default()
    };
    let chosen = write(
      &pending,
      &ThemeChoice::Named("custom".into()),
      &config,
      &themes,
    );
    assert_eq!(chosen, Ok(Some(ThemeChoice::Named("custom_2".into()))));
    assert_eq!(
      std::fs::read_to_string(themes.join("custom.toml")).expect("kept"),
      "# mine\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
  }

  #[test]
  fn the_wallpaper_is_saved_without_touching_the_rest_of_the_file() {
    let dir = temp_dir("write-wallpaper");
    let config = dir.join("config.toml");
    std::fs::write(&config, "theme = \"ember\" # warm\n").expect("write");
    let wallpaper = Wallpaper {
      image: dir.join("sea.jpg"),
      dim: 0.25,
      blur: true,
      behind_sidebar: false,
    };
    let pending = Pending {
      wallpaper: Some(Some(wallpaper.clone())),
      ..Pending::default()
    };
    write(
      &pending,
      &ThemeChoice::Named("ember".into()),
      &config,
      &dir.join("themes"),
    )
    .expect("saves");
    let text = std::fs::read_to_string(&config).expect("config");
    assert!(text.starts_with("theme = \"ember\" # warm\n"), "{text}");
    let loaded = Config::load(&config).expect("loads").wallpaper;
    assert_eq!(loaded, Some(wallpaper));
    let _ = std::fs::remove_dir_all(&dir);
  }

  #[test]
  fn a_failed_write_comes_back_without_overwriting_newer_edits() {
    let wallpaper = |dim| Wallpaper {
      image: PathBuf::from("/a.jpg"),
      dim,
      blur: false,
      behind_sidebar: true,
    };
    let failed = Pending {
      theme: Some(edited_theme()),
      wallpaper: Some(Some(wallpaper(0.1))),
      ..Pending::default()
    };
    let mut pending = Pending::default();
    pending.restore(failed.clone());
    assert_eq!(pending, failed);

    // A style picked since replaces the failed colors; a newer wallpaper beats the failed one.
    let mut pending = Pending {
      choice: Some(ThemeChoice::Named("ember".into())),
      wallpaper: Some(Some(wallpaper(0.9))),
      ..Pending::default()
    };
    pending.restore(failed);
    assert_eq!(pending.theme, None);
    assert_eq!(pending.choice, Some(ThemeChoice::Named("ember".into())));
    assert_eq!(pending.wallpaper, Some(Some(wallpaper(0.9))));
  }

  #[cfg(unix)]
  #[test]
  fn saving_writes_through_a_symlink() {
    let dir = temp_dir("save-symlink");
    let target = dir.join("dotfiles-config.toml");
    let link = dir.join("config.toml");
    std::fs::write(&target, "old").expect("write");
    std::os::unix::fs::symlink(&target, &link).expect("link");
    save(&link, "new").expect("saves");
    assert!(
      std::fs::symlink_metadata(&link)
        .expect("meta")
        .file_type()
        .is_symlink()
    );
    assert_eq!(std::fs::read_to_string(&target).expect("target"), "new");
    let _ = std::fs::remove_dir_all(&dir);
  }

  #[test]
  fn a_failed_save_says_which_file_and_why() {
    let message = save_failure(
      Path::new("/a/config.toml"),
      "Permission denied (os error 13)",
    );
    assert_eq!(
      message,
      "Couldn't save /a/config.toml: Permission denied (os error 13)."
    );
    let dir = temp_dir("write-fails");
    let blocker = dir.join("blocker");
    std::fs::write(&blocker, "").expect("write");
    let error = save(&blocker.join("config.toml"), "x").expect_err("a file is not a folder");
    assert!(error.starts_with("Couldn't save "), "{error}");
    let _ = std::fs::remove_dir_all(&dir);
  }
}
