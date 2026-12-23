//! Logos of coding agents and AI models, from Lobe Icons (MIT, see `assets/icons/agents`). They are
//! drawn in one color, as the interface's icons are.

macro_rules! logos {
  ($($(#[$doc:meta])* $logo:ident => $name:literal),+ $(,)?) => {
    /// Whose logo it is.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Logo {
      $($(#[$doc])* $logo),+
    }

    impl Logo {
      /// The asset path of the logo.
      pub fn path(self) -> &'static str {
        match self {
          $(Self::$logo => concat!("icons/agents/", $name, ".svg")),+
        }
      }
    }

    const LOGOS: &[(Logo, &[u8])] = &[$((
      Logo::$logo,
      include_bytes!(concat!("../assets/icons/agents/", $name, ".svg")),
    )),+];
  };
}

logos! {
  Claude => "claude",
  Copilot => "githubcopilot",
  Cursor => "cursor",
  DeepSeek => "deepseek",
  Gemini => "gemini",
  Grok => "grok",
  Kimi => "kimi",
  Meta => "meta",
  MiniMax => "minimax",
  Mistral => "mistral",
  OpenAi => "openai",
  OpenCode => "opencode",
  Pi => "pi",
  Qwen => "qwen",
  /// The makers of the GLM models.
  Zai => "zai",
}

/// A bundled logo's bytes, by its asset path.
pub fn logo(path: &str) -> Option<&'static [u8]> {
  LOGOS
    .iter()
    .find(|(logo, _)| logo.path() == path)
    .map(|(_, svg)| *svg)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn every_logo_rasterizes_to_visible_pixels() {
    let renderer = gpui::SvgRenderer::new(std::sync::Arc::new(()));
    for (logo, bytes) in LOGOS {
      let path = logo.path();
      let image = renderer.render_single_frame(bytes, 1.0).expect(path);
      let pixels = image.as_bytes(0).expect("first frame");
      assert!(
        pixels.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 0),
        "{path}"
      );
    }
  }
}
