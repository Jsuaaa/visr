//! Session model lookups and their graph labels.

use super::*;
use crate::agents::{Model, Probe};

/// How long after a change in a terminal its agent's session is read. Claude Code writes an answer
/// about a tenth of a second after it says the turn ended.
const SESSION_WRITE_DELAY: Duration = Duration::from_millis(500);

/// A model label belongs to the input that produced it, not to the terminal address alone.
pub(super) struct ModelLook {
  probe: Probe,
  model: Model,
  task: Option<Task<()>>,
}

impl Workspace {
  pub(super) fn agent_model(&self, address: &str) -> Option<&str> {
    self.model_looks.get(address)?.model.name()
  }

  /// Starts fresh after a snapshot replaces the core state.
  pub(super) fn reset_model_looks(&mut self, cx: &mut Context<Self>) {
    if self.config.graph_view {
      self.clear_model_looks();
      self.sync_model_looks(None, cx);
    }
  }

  /// Stops work as soon as the graph is disabled, without changing cards mid-fade.
  pub(super) fn look_at_models(&mut self, cx: &mut Context<Self>) {
    if self.config.graph_view {
      self.reset_model_looks(cx);
    } else if self.graph.is_some() {
      for look in self.model_looks.values_mut() {
        look.task = None;
      }
    } else {
      self.clear_model_looks();
    }
  }

  pub(super) fn clear_model_looks(&mut self) {
    if self
      .model_looks
      .values()
      .any(|look| look.model.name().is_some())
    {
      self.model_revision += 1;
    }
    self.model_looks.clear();
  }

  /// Checks other terminals too when one may have started or stopped sharing their folder.
  pub(super) fn sync_model_looks(&mut self, changed: Option<&str>, cx: &mut Context<Self>) {
    if !self.config.graph_view {
      return;
    }
    if let Some(address) = changed {
      self.look_at_model(address, cx);
    }
    let addresses: Vec<_> = self
      .terminals
      .list()
      .iter()
      .filter(|terminal| Some(terminal.address.as_str()) != changed)
      .map(|terminal| terminal.address.clone())
      .collect();
    let delay = changed.map_or(Duration::ZERO, |_| SESSION_WRITE_DELAY);
    for address in addresses {
      self.probe_model(&address, delay, false, cx);
    }
  }

  pub(super) fn forget_model(&mut self, address: &str) {
    if self
      .model_looks
      .remove(address)
      .is_some_and(|look| look.model.name().is_some())
    {
      self.model_revision += 1;
    }
  }

  /// Rechecks the model after an agent starts or ends a turn.
  pub(super) fn look_at_model(&mut self, address: &str, cx: &mut Context<Self>) {
    if self.config.graph_view {
      self.probe_model(address, SESSION_WRITE_DELAY, true, cx);
    }
  }

  fn probe_model(&mut self, address: &str, delay: Duration, refresh: bool, cx: &mut Context<Self>) {
    let probe = self
      .terminals
      .get(address)
      .and_then(|terminal| Probe::of(terminal, self.terminals.list()));
    let Some(mut probe) = probe else {
      self.forget_model(address);
      return;
    };
    if let Some(previous) = self.model_looks.get(address) {
      probe.keep_folder_ambiguity(&previous.probe);
    }
    let same_probe = self
      .model_looks
      .get(address)
      .is_some_and(|look| look.probe == probe);
    if same_probe && !refresh {
      return;
    }
    if !same_probe {
      self.forget_model(address);
    }
    let model = self
      .model_looks
      .remove(address)
      .map_or_else(Model::default, |look| look.model);
    let previous = model.clone();
    let address = address.to_string();
    let looked_at = address.clone();
    let read = probe.clone();
    let task = cx.spawn(async move |this, cx| {
      cx.background_executor().timer(delay).await;
      let model = cx
        .background_executor()
        .spawn(async move { read.model(&previous) })
        .await;
      let _ = this.update(cx, |workspace, cx| {
        if workspace.config.graph_view
          && let Some(look) = workspace.model_looks.get_mut(&looked_at)
        {
          let label_changed = look.model.name() != model.name();
          look.model = model;
          if label_changed {
            workspace.model_revision += 1;
            cx.notify();
          }
        }
      });
    });
    self.model_looks.insert(
      address,
      ModelLook {
        probe,
        model,
        task: Some(task),
      },
    );
  }
}
