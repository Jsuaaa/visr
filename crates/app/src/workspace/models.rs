//! Keeping the model of each agent current, for the graph's cards.

use super::*;
use crate::agents::Probe;

impl Workspace {
  /// Looks up the model of every agent there is.
  pub(super) fn look_at_models(&mut self, cx: &mut Context<Self>) {
    let addresses: Vec<String> = self
      .terminals
      .list()
      .iter()
      .map(|terminal| terminal.address.clone())
      .collect();
    for address in addresses {
      self.look_at_model(&address, cx);
    }
  }

  /// Looks up the model of the agent in `address` off the UI thread, and forgets the last one when
  /// no agent runs there now. An agent whose model can't be told keeps the last one seen.
  pub(super) fn look_at_model(&mut self, address: &str, cx: &mut Context<Self>) {
    let probe = self
      .terminals
      .get(address)
      .filter(|terminal| terminal.state == TerminalState::Live)
      .and_then(|terminal| Probe::of(terminal, self.terminals.list()));
    let Some(probe) = probe else {
      self.models.remove(address);
      self.model_looks.remove(address);
      return;
    };
    let address = address.to_string();
    let looked_at = address.clone();
    let look = cx.spawn(async move |this, cx| {
      let model = cx
        .background_executor()
        .spawn(async move { probe.model() })
        .await;
      let _ = this.update(cx, |workspace, cx| {
        if let Some(model) = model
          && workspace.models.get(&looked_at) != Some(&model)
        {
          workspace.models.insert(looked_at, model);
          cx.notify();
        }
      });
    });
    self.model_looks.insert(address, look);
  }
}
