//! Which coding agent runs in a terminal, and which model it uses. The core doesn't say the model,
//! so it is read from where each agent keeps its own sessions, else from the agent's command line.

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

use hc_proto::types::Terminal;
use serde_json::Value;
use ui::logos::Logo;

/// How much of the end of a session is read. Long tool results sit between two mentions of the
/// model, so it is more than a few lines.
const TAIL: u64 = 2 * 1024 * 1024;
/// How recently a session has to be written to be the one of an agent that just changed status,
/// when several run in its folder.
const JUST_WRITTEN: Duration = Duration::from_secs(5);
/// The latest OpenCode sessions, to look through for the terminal's folder.
const OPENCODE_QUERY: &str = "SELECT directory, model FROM session WHERE parent_id IS NULL \
                              ORDER BY time_updated DESC LIMIT 50";

/// A coding agent Visr knows by its logo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Agent {
  Claude,
  Codex,
  Copilot,
  Cursor,
  Gemini,
  OpenCode,
  Pi,
}

/// The commands and names each agent goes by.
const NAMES: &[(&str, Agent)] = &[
  ("claude", Agent::Claude),
  ("claude-code", Agent::Claude),
  ("codex", Agent::Codex),
  ("copilot", Agent::Copilot),
  ("cursor-agent", Agent::Cursor),
  ("gemini", Agent::Gemini),
  ("gemini-cli", Agent::Gemini),
  ("opencode", Agent::OpenCode),
  ("pi", Agent::Pi),
  ("pi-coding-agent", Agent::Pi),
];

/// What runs an agent that is a script.
const INTERPRETERS: &[&str] = &["node", "bun", "deno"];

/// A command's name, without its folder or the extension of a program or a script.
fn command_name(command: &str) -> &str {
  let file = command.rsplit(['/', '\\']).next().unwrap_or(command);
  [".exe", ".cmd", ".js", ".mjs", ".cjs"]
    .iter()
    .find_map(|extension| file.strip_suffix(extension))
    .unwrap_or(file)
}

impl Agent {
  /// The agent in `terminal`, from what its program says it is, else from what runs in it.
  pub(crate) fn of(terminal: &Terminal) -> Option<Self> {
    let app = terminal.status.as_ref().map(|status| status.app.as_str());
    let foreground = terminal.foreground.as_ref();
    let program = foreground.map(|foreground| foreground.name.as_str());
    let command = foreground.map_or(terminal.argv.as_slice(), |foreground| &foreground.argv);
    // What a command is given may be a file of that name, but a script comes after its interpreter.
    let is_script = command
      .first()
      .is_some_and(|first| INTERPRETERS.contains(&command_name(first)));
    app
      .into_iter()
      .chain(program)
      .chain(
        command
          .iter()
          .take(1 + usize::from(is_script))
          .map(String::as_str),
      )
      .find_map(Self::named)
  }

  fn named(command: &str) -> Option<Self> {
    let name = command_name(command);
    NAMES
      .iter()
      .find(|(known, _)| name.eq_ignore_ascii_case(known))
      .map(|(_, agent)| *agent)
  }

  pub(crate) fn logo(self) -> Logo {
    match self {
      Self::Claude => Logo::Claude,
      Self::Codex => Logo::OpenAi,
      Self::Copilot => Logo::Copilot,
      Self::Cursor => Logo::Cursor,
      Self::Gemini => Logo::Gemini,
      Self::OpenCode => Logo::OpenCode,
      Self::Pi => Logo::Pi,
    }
  }
}

/// The logo of whoever makes `model`, by the family in its name. `None` for one Visr doesn't know.
pub(crate) fn model_logo(model: &str) -> Option<Logo> {
  const FAMILIES: &[(&str, Logo)] = &[
    ("claude", Logo::Claude),
    ("opus", Logo::Claude),
    ("sonnet", Logo::Claude),
    ("haiku", Logo::Claude),
    ("fable", Logo::Claude),
    ("gpt", Logo::OpenAi),
    ("codex", Logo::OpenAi),
    ("gemini", Logo::Gemini),
    ("gemma", Logo::Gemini),
    ("grok", Logo::Grok),
    ("deepseek", Logo::DeepSeek),
    ("mistral", Logo::Mistral),
    ("devstral", Logo::Mistral),
    ("codestral", Logo::Mistral),
    ("qwen", Logo::Qwen),
    ("kimi", Logo::Kimi),
    ("glm", Logo::Zai),
    ("llama", Logo::Meta),
    ("minimax", Logo::MiniMax),
  ];
  let name = model.to_ascii_lowercase();
  let known = FAMILIES
    .iter()
    .find(|(family, _)| name.contains(family))
    .map(|(_, logo)| *logo);
  // OpenAI's reasoning models are an `o` and a number.
  let is_o_series = || {
    let mut letters = name.chars();
    letters.next() == Some('o') && letters.next().is_some_and(|next| next.is_ascii_digit())
  };
  known.or_else(|| is_o_series().then_some(Logo::OpenAi))
}

/// What is needed to find an agent's model, taken from its terminal so it can be read off the UI
/// thread.
#[derive(Debug, Clone)]
pub(crate) struct Probe {
  agent: Agent,
  pid: Option<u32>,
  cwd: PathBuf,
  /// The command lines of what runs in the terminal and of what it started with.
  commands: Vec<Vec<String>>,
  /// Another terminal runs the same agent in the same folder, so the latest session there may be
  /// that one's.
  shares_folder: bool,
}

impl Probe {
  /// The probe for the agent in `terminal`, if there is one, among all the terminals of the core.
  pub(crate) fn of(terminal: &Terminal, all: &[Terminal]) -> Option<Self> {
    let agent = Agent::of(terminal)?;
    let cwd = cwd_of(terminal);
    let shares_folder = all.iter().any(|other| {
      other.address != terminal.address && cwd_of(other) == cwd && Agent::of(other) == Some(agent)
    });
    let foreground = terminal.foreground.as_ref();
    Some(Self {
      agent,
      pid: foreground.map(|foreground| foreground.pid),
      cwd: PathBuf::from(cwd),
      commands: foreground
        .map(|foreground| foreground.argv.clone())
        .into_iter()
        .chain([terminal.argv.clone()])
        .collect(),
      shares_folder,
    })
  }

  /// The model the agent uses now, without its provider. It reads files and may run the agent's own
  /// command, so never on the UI thread.
  pub(crate) fn model(&self) -> Option<String> {
    let home = std::env::home_dir()?;
    let folder = |variable: &str, default: &str| {
      std::env::var_os(variable).map_or_else(|| home.join(default), PathBuf::from)
    };
    let from_session = match self.agent {
      Agent::Claude => self.claude_model(&folder("CLAUDE_CONFIG_DIR", ".claude")),
      Agent::Codex => self.codex_model(&folder("CODEX_HOME", ".codex")),
      Agent::Pi => self.pi_model(&folder("PI_CODING_AGENT_DIR", ".pi/agent")),
      Agent::OpenCode => self.opencode_model(),
      Agent::Copilot | Agent::Cursor | Agent::Gemini => None,
    };
    from_session
      .or_else(|| self.flag(&["--model", "-m"]).map(str::to_string))
      .map(|model| short_name(&model).to_string())
      .filter(|model| !model.is_empty())
  }

  /// The value of the first of `names` on a command line, as `--model x` or `--model=x`.
  fn flag(&self, names: &[&str]) -> Option<&str> {
    self.commands.iter().find_map(|command| {
      command.iter().enumerate().find_map(|(index, argument)| {
        if names.contains(&argument.as_str()) {
          return command.get(index + 1).map(String::as_str);
        }
        let (name, value) = argument.split_once('=')?;
        names.contains(&name).then_some(value)
      })
    })
  }

  /// Claude Code notes the session of each of its processes, and the model of each answer in the
  /// session.
  fn claude_model(&self, config: &Path) -> Option<String> {
    let running = config.join("sessions").join(format!("{}.json", self.pid?));
    let running: Value = serde_json::from_slice(&std::fs::read(running).ok()?).ok()?;
    let session = running["sessionId"].as_str()?;
    let folder: String = running["cwd"]
      .as_str()?
      .chars()
      .map(|letter| match letter {
        'a'..='z' | 'A'..='Z' | '0'..='9' => letter,
        _ => '-',
      })
      .collect();
    let path = config
      .join("projects")
      .join(folder)
      .join(format!("{session}.jsonl"));
    last_in(&path, claude_line)
  }

  /// Codex writes the model at the start of each turn. Its sessions are filed by day, so the folder
  /// is in each one's first line.
  fn codex_model(&self, config: &Path) -> Option<String> {
    let mut sessions = Vec::new();
    sessions_under(&config.join("sessions"), &mut sessions);
    sessions.sort_unstable_by_key(|(modified, _)| std::cmp::Reverse(*modified));
    let (modified, path) = sessions
      .into_iter()
      .take(50)
      .find(|(_, path)| codex_folder(path).is_some_and(|folder| folder == self.cwd))?;
    self
      .can_trust(modified)
      .then(|| last_in(&path, codex_line))?
  }

  /// Pi keeps a folder of sessions for each folder it runs in, and notes the model when it changes
  /// and in each answer.
  fn pi_model(&self, config: &Path) -> Option<String> {
    if let Some(session) = self.flag(&["--session"]) {
      return last_in(Path::new(session), pi_line);
    }
    let cwd = self.cwd.to_string_lossy();
    let folder = cwd
      .trim_start_matches(['/', '\\'])
      .replace(['/', '\\', ':'], "-");
    let folder = config.join("sessions").join(format!("--{folder}--"));
    let (modified, path) = std::fs::read_dir(folder)
      .ok()?
      .filter_map(|entry| session_file(&entry.ok()?.path()))
      .max_by_key(|(modified, _)| *modified)?;
    self.can_trust(modified).then(|| last_in(&path, pi_line))?
  }

  /// OpenCode keeps its sessions in a database, which its own command reads.
  fn opencode_model(&self) -> Option<String> {
    if self.shares_folder {
      return None;
    }
    let home = std::env::home_dir()?;
    // An app opened from the desktop may not have the shell's PATH.
    let output = [
      PathBuf::from("opencode"),
      home.join(".opencode/bin/opencode"),
      PathBuf::from("/opt/homebrew/bin/opencode"),
      PathBuf::from("/usr/local/bin/opencode"),
    ]
    .into_iter()
    .find_map(|program| {
      let mut command = Command::new(program);
      crate::editors::no_console(&mut command);
      command.args(["db", "--format", "json", OPENCODE_QUERY]);
      command.output().ok()
    })?;
    let sessions: Vec<Value> = serde_json::from_slice(&output.stdout).ok()?;
    let session = sessions
      .iter()
      .find(|session| session["directory"].as_str().map(Path::new) == Some(&self.cwd))?;
    opencode_session(session)
  }

  /// Whether the latest session of the folder, written at `modified`, is this terminal's.
  fn can_trust(&self, modified: SystemTime) -> bool {
    let just_written = || modified.elapsed().is_ok_and(|age| age < JUST_WRITTEN);
    !self.shares_folder || just_written()
  }
}

fn cwd_of(terminal: &Terminal) -> &str {
  terminal
    .foreground
    .as_ref()
    .map_or(&terminal.cwd, |foreground| &foreground.cwd)
}

/// A model's name without its provider before it or its effort after it:
/// `github-copilot/gpt-6-luna:low` is `gpt-6-luna`.
fn short_name(model: &str) -> &str {
  let name = model.rsplit('/').next().unwrap_or(model);
  name.split([':', '[']).next().unwrap_or(name)
}

fn claude_line(line: &Value) -> Option<&str> {
  if line["type"] != "assistant" || line["isSidechain"] == true {
    return None;
  }
  // Claude Code's own messages, such as an API error, name a model that isn't one.
  line["message"]["model"]
    .as_str()
    .filter(|model| *model != "<synthetic>")
}

fn codex_line(line: &Value) -> Option<&str> {
  (line["type"] == "turn_context")
    .then(|| line["payload"]["model"].as_str())
    .flatten()
}

fn pi_line(line: &Value) -> Option<&str> {
  match line["type"].as_str()? {
    "model_change" => line["modelId"].as_str(),
    "message" => line["message"]["model"].as_str(),
    _ => None,
  }
}

/// The model of a row of OpenCode's sessions, which is JSON inside the row.
fn opencode_session(session: &Value) -> Option<String> {
  let model = &session["model"];
  let model = match model.as_str() {
    Some(text) => &serde_json::from_str(text).ok()?,
    None => model,
  };
  model["id"].as_str().map(str::to_string)
}

/// What `read` finds last in a session with one JSON value per line. Only the end is read.
fn last_in(path: &Path, read: impl Fn(&Value) -> Option<&str>) -> Option<String> {
  let mut file = File::open(path).ok()?;
  let length = file.metadata().ok()?.len();
  file
    .seek(SeekFrom::Start(length.saturating_sub(TAIL)))
    .ok()?;
  let mut end = Vec::new();
  file.read_to_end(&mut end).ok()?;
  // The first line may be cut, and then it doesn't parse.
  end.rsplit(|byte| *byte == b'\n').find_map(|line| {
    let line: Value = serde_json::from_slice(line).ok()?;
    read(&line).map(str::to_string)
  })
}

/// The folder a Codex session was started in.
fn codex_folder(path: &Path) -> Option<PathBuf> {
  let mut first = String::new();
  BufReader::new(File::open(path).ok()?)
    .take(TAIL)
    .read_line(&mut first)
    .ok()?;
  let first: Value = serde_json::from_str(&first).ok()?;
  first["payload"]["cwd"].as_str().map(PathBuf::from)
}

/// Every session file under `folder`, with when it was last written.
fn sessions_under(folder: &Path, found: &mut Vec<(SystemTime, PathBuf)>) {
  let Ok(entries) = std::fs::read_dir(folder) else {
    return;
  };
  for entry in entries.flatten() {
    let path = entry.path();
    // Not through links, which could lead back here.
    if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
      sessions_under(&path, found);
    } else {
      found.extend(session_file(&path));
    }
  }
}

fn session_file(path: &Path) -> Option<(SystemTime, PathBuf)> {
  if path.extension()? != "jsonl" {
    return None;
  }
  let modified = path.metadata().ok()?.modified().ok()?;
  Some((modified, path.to_path_buf()))
}

#[cfg(test)]
mod tests {
  use hc_proto::types::{Foreground, Status, StatusState, TerminalState};
  use serde_json::json;

  use super::*;

  fn terminal(address: &str, argv: &[&str], foreground: Option<(&str, &[&str])>) -> Terminal {
    let owned = |argv: &[&str]| argv.iter().map(|part| part.to_string()).collect::<Vec<_>>();
    Terminal {
      address: address.into(),
      name: None,
      argv: owned(argv),
      cwd: "/work".into(),
      state: TerminalState::Live,
      labels: Default::default(),
      cols: 80,
      rows: 24,
      title: String::new(),
      status: None,
      foreground: foreground.map(|(name, argv)| Foreground {
        pid: 7,
        name: name.into(),
        argv: owned(argv),
        cwd: "/work".into(),
      }),
      template: None,
      exit_code: None,
      reason: None,
      parent: None,
    }
  }

  /// A folder of its own for a test, removed when it ends.
  struct Scratch(PathBuf);

  impl Scratch {
    fn new(name: &str) -> Self {
      let path = std::env::temp_dir().join(format!("visr-agents-{name}-{}", std::process::id()));
      std::fs::create_dir_all(&path).expect("make the temp folder");
      Self(path)
    }

    fn write(&self, path: &str, lines: &[Value]) {
      let path = self.0.join(path);
      std::fs::create_dir_all(path.parent().expect("it is in the folder")).expect("folder");
      let text: Vec<String> = lines.iter().map(Value::to_string).collect();
      std::fs::write(path, text.join("\n")).expect("write");
    }
  }

  impl Drop for Scratch {
    fn drop(&mut self) {
      let _ = std::fs::remove_dir_all(&self.0);
    }
  }

  fn probe(terminal: &Terminal) -> Probe {
    Probe::of(terminal, std::slice::from_ref(terminal)).expect("an agent runs in it")
  }

  #[test]
  fn an_agent_is_known_by_its_command_its_script_or_its_status() {
    let shell = |foreground| terminal("t1", &["/bin/zsh", "-l"], Some(foreground));
    let of = |terminal: &Terminal| Agent::of(terminal);
    assert_eq!(of(&shell(("claude", &["claude"]))), Some(Agent::Claude));
    assert_eq!(
      of(&shell(("node", &["node", "/opt/bin/codex.js"]))),
      Some(Agent::Codex)
    );
    assert_eq!(
      of(&shell(("opencode", &["C:\\bin\\opencode.exe"]))),
      Some(Agent::OpenCode)
    );
    assert_eq!(of(&shell(("vim", &["vim", "claude", "pi.md"]))), None);
    let mut renamed = shell(("node", &["node", "cli.js"]));
    assert_eq!(of(&renamed), None);
    renamed.status = Some(Status {
      state: StatusState::Working,
      app: "pi".into(),
      title: String::new(),
      msg: String::new(),
      progress: None,
    });
    assert_eq!(of(&renamed), Some(Agent::Pi));
  }

  #[test]
  fn a_model_is_known_by_its_family() {
    for (model, logo) in [
      ("claude-opus-5-6", Logo::Claude),
      ("gpt-6.2-sol", Logo::OpenAi),
      ("o5-mini", Logo::OpenAi),
      ("Gemini-4-pro", Logo::Gemini),
      ("glm-5p3-fast", Logo::Zai),
    ] {
      assert_eq!(model_logo(model), Some(logo), "{model}");
    }
    assert_eq!(model_logo("olmo"), None);
  }

  #[test]
  fn the_command_line_names_the_model_without_provider_or_effort() {
    let named = |argv: &[&str]| {
      let terminal = terminal("t1", argv, None);
      let probe = probe(&terminal);
      probe
        .flag(&["--model", "-m"])
        .map(|model| short_name(model).to_string())
    };
    assert_eq!(
      named(&["pi", "--model", "github-copilot/gpt-6-luna:low"]).as_deref(),
      Some("gpt-6-luna")
    );
    assert_eq!(
      named(&["gemini", "--model=gemini-4-pro"]).as_deref(),
      Some("gemini-4-pro")
    );
    assert_eq!(named(&["codex", "-m"]), None);
  }

  #[test]
  fn claude_codes_model_is_the_last_one_that_answered() {
    let config = Scratch::new("claude");
    config.write(
      "sessions/7.json",
      &[json!({"sessionId": "s1", "cwd": "/my work"})],
    );
    let answer = |model: &str, side: bool| json!({"type": "assistant", "isSidechain": side, "message": {"model": model}});
    config.write(
      "projects/-my-work/s1.jsonl",
      &[
        answer("claude-sonnet-5-6", false),
        answer("claude-opus-5-6", false),
        answer("claude-haiku-5-5", true),
        answer("<synthetic>", false),
        json!({"type": "user", "message": {"content": "hi"}}),
      ],
    );
    let model = probe(&terminal("t1", &["claude"], Some(("claude", &["claude"]))));
    assert_eq!(
      model.claude_model(&config.0).as_deref(),
      Some("claude-opus-5-6")
    );
  }

  #[test]
  fn codexs_model_is_from_the_session_of_the_terminals_folder() {
    let config = Scratch::new("codex");
    let session = |cwd: &str, model: &str| {
      [
        json!({"type": "session_meta", "payload": {"cwd": cwd}}),
        json!({"type": "turn_context", "payload": {"cwd": cwd, "model": model}}),
        json!({"type": "event_msg", "payload": {"type": "token_count"}}),
      ]
    };
    config.write(
      "sessions/2026/12/22/rollout-a.jsonl",
      &session("/work", "gpt-6.2-sol"),
    );
    config.write(
      "sessions/2026/12/23/rollout-b.jsonl",
      &session("/other", "gpt-6-luna"),
    );
    let model = probe(&terminal("t1", &["codex"], None));
    assert_eq!(model.codex_model(&config.0).as_deref(), Some("gpt-6.2-sol"));
  }

  #[test]
  fn pis_model_is_the_latest_choice_or_answer() {
    let config = Scratch::new("pi");
    config.write(
      "sessions/--work--/s1.jsonl",
      &[
        json!({"type": "model_change", "modelId": "gpt-6-luna"}),
        json!({"type": "message", "message": {"role": "assistant", "model": "gpt-6-luna"}}),
        json!({"type": "model_change", "modelId": "claude-opus-5-6"}),
        json!({"type": "message", "message": {"role": "user"}}),
      ],
    );
    let alone = probe(&terminal("t1", &["pi"], None));
    assert_eq!(
      alone.pi_model(&config.0).as_deref(),
      Some("claude-opus-5-6")
    );
  }

  #[test]
  fn an_old_session_is_nobodys_when_two_agents_share_the_folder() {
    let both = [
      terminal("t1", &["pi"], None),
      terminal("t2", &["pi"], None),
      terminal("t3", &["codex"], None),
    ];
    let first = Probe::of(&both[0], &both).expect("pi runs in it");
    assert!(first.shares_folder);
    assert!(first.can_trust(SystemTime::now()));
    assert!(!first.can_trust(SystemTime::now() - Duration::from_secs(60)));
    let other = Probe::of(&both[2], &both).expect("codex runs in it");
    assert!(!other.shares_folder);
  }

  #[test]
  fn opencodes_model_is_json_inside_its_session() {
    let text = json!({"directory": "/work", "model": "{\"id\":\"kimi-k3\",\"providerID\":\"x\"}"});
    assert_eq!(opencode_session(&text).as_deref(), Some("kimi-k3"));
    let value = json!({"model": {"id": "glm-5"}});
    assert_eq!(opencode_session(&value).as_deref(), Some("glm-5"));
    assert_eq!(opencode_session(&json!({"model": null})), None);
  }
}
