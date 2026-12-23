//! Tests for the folder graph.

use super::*;
use crate::layout::Axis;
use crate::layout::testing::{core, folder, id, layout_with, top};
use crate::sidebar::{Subagents, sidebar_items};
use hc_proto::types::{Status, StatusState, TerminalState};

fn terminal<'a>(terminals: &'a mut Terminals, address: &str) -> &'a mut hc_proto::types::Terminal {
  terminals
    .terminals
    .iter_mut()
    .find(|terminal| terminal.address == address)
    .expect("the fixture has this terminal")
}

fn started(terminals: &mut Terminals, child: &str, parent: &str) {
  terminal(terminals, child).parent = Some(parent.to_string());
}

fn base() -> (Vec<SidebarItem>, Terminals) {
  let terminals = core(&["t1", "t2", "t3", "t4", "t5"]);
  let layout = layout_with(&[], vec![folder(1, false, &["t1", "t2"]), top("t3")]);
  (
    sidebar_items(&layout, &terminals, Subagents::InGraph),
    terminals,
  )
}

fn graph_of(items: &[SidebarItem], terminals: &Terminals) -> Graph {
  graph(items, &Scope::Folder(id(1)), terminals).expect("folder 1 exists")
}

fn names(row: &[&str]) -> Vec<String> {
  row.iter().map(|address| address.to_string()).collect()
}

fn line(from: &str, to: &str) -> Line {
  Line {
    from: from.into(),
    to: to.into(),
  }
}

/// `t4` and `t5` started by `t1`.
fn fan() -> Graph {
  let (items, mut terminals) = base();
  started(&mut terminals, "t4", "t1");
  started(&mut terminals, "t5", "t1");
  graph_of(&items, &terminals)
}

#[test]
fn the_graph_holds_the_folders_sessions_in_sidebar_order() {
  let (items, terminals) = base();
  let graph = graph_of(&items, &terminals);
  assert!(graph.rows.is_empty());
  assert_eq!(graph.unconnected, names(&["t1", "t2"]));
  assert!(graph.lines.is_empty());
}

#[test]
fn a_missing_folder_has_no_graph() {
  let (items, terminals) = base();
  assert_eq!(graph(&items, &Scope::Folder(id(9)), &terminals), None);
}

#[test]
fn subagents_hang_under_the_session_that_started_them() {
  let (items, mut terminals) = base();
  started(&mut terminals, "t4", "t1");
  let graph = graph_of(&items, &terminals);
  assert_eq!(graph.rows, vec![names(&["t1"]), names(&["t4"])]);
  assert_eq!(graph.unconnected, names(&["t2"]));
  assert_eq!(graph.lines, vec![line("t1", "t4")]);
}

#[test]
fn deeper_subagents_go_a_row_further_down() {
  let (items, mut terminals) = base();
  started(&mut terminals, "t4", "t1");
  started(&mut terminals, "t5", "t4");
  let graph = graph_of(&items, &terminals);
  assert_eq!(
    graph.rows,
    vec![names(&["t1"]), names(&["t4"]), names(&["t5"])]
  );
}

#[test]
fn children_of_one_session_sit_side_by_side_by_address() {
  let (items, mut terminals) = base();
  started(&mut terminals, "t5", "t1");
  started(&mut terminals, "t4", "t1");
  let graph = graph_of(&items, &terminals);
  assert_eq!(graph.rows, vec![names(&["t1"]), names(&["t4", "t5"])]);
}

#[test]
fn a_subagent_goes_with_its_session_wherever_it_was_filed() {
  let mut terminals = core(&["t1", "t2", "t3", "t4", "t5"]);
  started(&mut terminals, "t4", "t1");
  let layout = layout_with(
    &[],
    vec![folder(1, false, &["t1", "t2"]), folder(2, false, &["t4"])],
  );
  let items = sidebar_items(&layout, &terminals, Subagents::InGraph);
  let graph = graph_of(&items, &terminals);
  assert_eq!(graph.lines, vec![line("t1", "t4")]);
}

#[test]
fn a_finished_session_stays_without_lines() {
  let (items, mut terminals) = base();
  started(&mut terminals, "t4", "t1");
  terminal(&mut terminals, "t1").state = TerminalState::Finished;
  let graph = graph_of(&items, &terminals);
  assert!(graph.lines.is_empty());
  assert_eq!(graph.unconnected, names(&["t1", "t4", "t2"]));
}

#[test]
fn spots_center_each_row() {
  let graph = fan();
  let spot = |address| graph.spot(address);
  assert_eq!(
    spot("t1"),
    Some(Spot {
      row: 0,
      offset: 0.0
    })
  );
  assert_eq!(
    spot("t4"),
    Some(Spot {
      row: 1,
      offset: -0.5
    })
  );
  assert_eq!(
    spot("t5"),
    Some(Spot {
      row: 1,
      offset: 0.5
    })
  );
  assert_eq!(
    spot("t2"),
    Some(Spot {
      row: 2,
      offset: 0.0
    })
  );
  assert!(graph.is_unconnected_row(2));
  assert!(!graph.is_unconnected_row(1));
}

#[test]
fn steps_move_to_the_nearest_node() {
  let graph = fan();
  assert_eq!(graph.step("t1", Toward::Down), Some("t4"));
  assert_eq!(graph.step("t4", Toward::Right), Some("t5"));
  assert_eq!(graph.step("t5", Toward::Up), Some("t1"));
  assert_eq!(graph.step("t4", Toward::Down), Some("t2"));
  assert_eq!(graph.step("t5", Toward::Right), None);
  assert_eq!(graph.step("t1", Toward::Up), None);
  assert_eq!(graph.step("t1", Toward::Left), None);
}

#[test]
fn status_changes_do_not_move_nodes() {
  let (items, mut terminals) = base();
  let before = graph_of(&items, &terminals);
  let status = |state| {
    Some(Status {
      state,
      app: String::new(),
      title: String::new(),
      msg: String::new(),
      progress: None,
    })
  };
  terminal(&mut terminals, "t1").status = status(StatusState::Working);
  terminal(&mut terminals, "t2").status = status(StatusState::Blocked);
  assert_eq!(graph_of(&items, &terminals), before);
}

#[test]
fn selection_stays_or_falls_back() {
  let mut terminals = core(&["t1", "t2", "t3", "t4", "t5"]);
  started(&mut terminals, "t4", "t1");
  let layout = layout_with(
    &[],
    vec![
      folder(1, false, &["t1", "t2"]),
      top("t3"),
      folder(2, false, &[]),
    ],
  );
  let items = sidebar_items(&layout, &terminals, Subagents::InGraph);
  let graph = graph_of(&items, &terminals);
  assert_eq!(graph.pick(["t4"]), Some("t4".to_string()));
  assert_eq!(graph.pick(["t9", "t2"]), Some("t2".to_string()));
  assert_eq!(graph.pick(["t9", "t3"]), Some("t1".to_string()));
  let empty = super::graph(&items, &Scope::Folder(id(2)), &terminals).expect("folder 2 exists");
  assert_eq!(empty.pick(["t1"]), None);
}

fn status(title: &str, msg: &str) -> Option<Status> {
  Some(Status {
    state: StatusState::Working,
    app: String::new(),
    title: title.into(),
    msg: msg.into(),
    progress: None,
  })
}

#[test]
fn a_node_reads_like_its_own_row() {
  let mut terminals = core(&["t1", "t2", "t3"]);
  terminal(&mut terminals, "t2").title = "claude".into();
  let mut layout = layout_with(&[], vec![top("t1")]);
  layout.names.insert("t1".into(), "api".into());
  layout.new_tab("t2");
  layout.split(Axis::Horizontal, "t3");
  layout.tabs[0].name = Some("pair".into());
  let items = sidebar_items(&layout, &terminals, Subagents::InGraph);
  let label = |address| node_label(&layout, &terminals, &items, address);
  assert_eq!(label("t1"), "api");
  assert_eq!(label("t2"), "claude");
  assert_eq!(label("t9"), "t9");
}

#[test]
fn activity_prefers_the_title_then_the_message() {
  let mut terminals = core(&["t1", "t2", "t3", "t4"]);
  terminal(&mut terminals, "t1").status = status("Editing x.rs", "m");
  terminal(&mut terminals, "t2").status = status("", "Waiting");
  terminal(&mut terminals, "t3").status = status("", "");
  let activity_of = |address| activity(terminals.get(address).expect("the fixture has it"));
  assert_eq!(activity_of("t1"), Some("Editing x.rs"));
  assert_eq!(activity_of("t2"), Some("Waiting"));
  assert_eq!(activity_of("t3"), None);
  assert_eq!(activity_of("t4"), None);
}

#[test]
fn sessions_that_name_each_other_as_parent_still_make_a_graph() {
  let mut terminals = core(&["t1", "t2", "t3", "t4", "t5"]);
  let layout = layout_with(&[], vec![folder(1, false, &["t1", "t2", "t4"])]);
  let items = sidebar_items(&layout, &terminals, Subagents::InGraph);
  started(&mut terminals, "t1", "t4");
  started(&mut terminals, "t4", "t1");
  let graph = graph_of(&items, &terminals);
  let mut nodes: Vec<&str> = graph.nodes().collect();
  nodes.sort_unstable();
  assert_eq!(nodes, ["t1", "t2", "t4"]);
}

#[test]
fn a_session_outside_folders_has_a_graph_of_its_own() {
  let (items, mut terminals) = base();
  started(&mut terminals, "t4", "t3");
  let graph = graph(&items, &Scope::Row("t3".into()), &terminals).expect("t3 has a row");
  assert_eq!(graph.rows, vec![names(&["t3"]), names(&["t4"])]);
  assert!(graph.unconnected.is_empty());
}

#[test]
fn a_subagent_that_failed_stays_under_its_session() {
  let (items, mut terminals) = base();
  started(&mut terminals, "t4", "t1");
  let child = terminal(&mut terminals, "t4");
  child.state = TerminalState::Finished;
  child.exit_code = Some(1);
  assert_eq!(graph_of(&items, &terminals).lines, vec![line("t1", "t4")]);
  terminal(&mut terminals, "t4").exit_code = Some(0);
  assert!(graph_of(&items, &terminals).lines.is_empty());
}
