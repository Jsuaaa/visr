//! Writing the appearance panel's changes: the theme file, `config.toml` and the wallpaper copy.
//! Plain functions over paths, run off the UI thread.

use std::fmt::Display;
use std::path::{Path, PathBuf};

use config::{ThemeChoice, Wallpaper};
use theme::Theme;

/// Changes made in memory that are not in a file yet. Kept together so a slider moved right after
/// a color still writes both.
#[derive(Debug, Default, PartialEq)]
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
/// `custom` one.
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

/// `custom`, or `custom_2`, `custom_3`... when a theme file the person wrote by hand has that
/// name: the panel only overwrites its own files.
fn custom_theme_name(themes_dir: &Path) -> String {
  let mut number = 1;
  loop {
    let name = match number {
      1 => "custom".to_string(),
      _ => format!("custom_{number}"),
    };
    let free = match std::fs::read_to_string(themes_dir.join(format!("{name}.toml"))) {
      Ok(text) => theme::is_panel_owned(&text),
      Err(_) => true,
    };
    if free {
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

/// Writes `text` to a sibling file and moves it into place, so the config watcher and a theme
/// reload never read half a file.
fn save(path: &Path, text: &str) -> Result<(), String> {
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
  fn custom_theme_name_skips_hand_written_files() {
    let dir = temp_dir("custom-name");
    assert_eq!(custom_theme_name(&dir), "custom");
    std::fs::write(dir.join("custom.toml"), "[meta]\nname = \"mine\"\n").expect("write");
    assert_eq!(custom_theme_name(&dir), "custom_2");
    std::fs::write(dir.join("custom_2.toml"), "# hand written\n").expect("write");
    assert_eq!(custom_theme_name(&dir), "custom_3");
    std::fs::write(
      dir.join("custom.toml"),
      format!("{}\n", theme::PANEL_HEADER),
    )
    .expect("write");
    assert_eq!(custom_theme_name(&dir), "custom");
    let _ = std::fs::remove_dir_all(&dir);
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
