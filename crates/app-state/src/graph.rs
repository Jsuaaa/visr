//! Sessions as a graph: a folder's or a single one, the subagents they started, and where each
//! sits.

use std::collections::HashSet;

use hc_proto::types::{Terminal, TerminalState};

use crate::layout::{FolderId, Layout};
use crate::sidebar::{SidebarItem, find_row};
use crate::{Terminals, display_name, entry_label};

/// A line from a session to a subagent it started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
  pub from: String,
  pub to: String,
}

/// Whose sessions a graph shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
  Folder(FolderId),
  /// The sidebar row that holds this terminal.
  Row(String),
}

/// Sessions laid out: rows of sessions with lines, top down, then the rest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Graph {
  /// Sessions with at least one line. A session sits one row below the one that started it.
  pub rows: Vec<Vec<String>>,
  /// Sessions with no line, drawn last, after a gap.
  pub unconnected: Vec<String>,
  pub lines: Vec<Line>,
}

/// Where a node sits: its row from the top (the unconnected row is `rows.len()`), and its
/// offset from the middle of that row, in node widths.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
  pub row: usize,
  pub offset: f32,
}

/// A keyboard step between nodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toward {
  Up,
  Down,
  Left,
  Right,
}

/// The sessions in `scope` and the subagents they started, laid out as a graph. `None` when the
/// folder or the row isn't in `items`.
pub fn graph(items: &[SidebarItem], scope: &Scope, terminals: &Terminals) -> Option<Graph> {
  let rows = match scope {
    Scope::Folder(id) => items.iter().find_map(|item| match item {
      SidebarItem::Folder(held) if held.id == *id => Some(held.rows.as_slice()),
      _ => None,
    })?,
    Scope::Row(address) => std::slice::from_ref(find_row(items, address)?),
  };
  let mut order: Vec<&str> = Vec::new();
  let mut seen: HashSet<&str> = HashSet::new();
  let members = rows.iter().flat_map(|entry| entry.terminals());
  for member in members {
    walk(member, terminals, &mut seen, &mut order);
  }

  let parent_of = |address: &str| line_parent(address, &seen, terminals);
  let lines: Vec<Line> = order
    .iter()
    .filter_map(|&to| {
      let from = parent_of(to)?;
      Some(Line {
        from: from.to_string(),
        to: to.to_string(),
      })
    })
    .collect();
  let linked: HashSet<&str> = lines
    .iter()
    .flat_map(|line| [line.from.as_str(), line.to.as_str()])
    .collect();

  let mut rows: Vec<Vec<String>> = Vec::new();
  let mut unconnected = Vec::new();
  for &address in &order {
    if !linked.contains(address) {
      unconnected.push(address.to_string());
      continue;
    }
    let depth = depth_of(address, order.len(), parent_of);
    if rows.len() <= depth {
      rows.resize_with(depth + 1, Vec::new);
    }
    rows[depth].push(address.to_string());
  }
  Some(Graph {
    rows,
    unconnected,
    lines,
  })
}

impl Graph {
  /// Every node in reading order: rows top down and left to right, then the unconnected row.
  pub fn nodes(&self) -> impl Iterator<Item = &str> + '_ {
    self
      .rows
      .iter()
      .flatten()
      .chain(&self.unconnected)
      .map(String::as_str)
  }

  /// Where `address` sits, if it is a node.
  pub fn spot(&self, address: &str) -> Option<Spot> {
    (0..=self.rows.len()).find_map(|row| {
      let nodes = self.row(row);
      let column = nodes.iter().position(|node| node == address)?;
      Some(Spot {
        row,
        offset: offset(column, nodes.len()),
      })
    })
  }

  /// Whether `row` is the unconnected row, so it is drawn after its gap.
  pub fn is_unconnected_row(&self, row: usize) -> bool {
    row == self.rows.len()
  }

  /// The node one step `toward` a direction from `from`. Up and down go to the nearest row with
  /// nodes, and take the node closest to `from`, the left one on a tie. Left and right take the
  /// neighbor in the same row.
  pub fn step(&self, from: &str, toward: Toward) -> Option<&str> {
    let spot = self.spot(from)?;
    let nodes = self.row(spot.row);
    let column = nodes.iter().position(|node| node == from)?;
    let target = match toward {
      Toward::Left => return nodes.get(column.checked_sub(1)?).map(String::as_str),
      Toward::Right => return nodes.get(column + 1).map(String::as_str),
      Toward::Up => (0..spot.row).rev().find(|&row| !self.row(row).is_empty())?,
      Toward::Down => (spot.row + 1..=self.rows.len()).find(|&row| !self.row(row).is_empty())?,
    };
    let nodes = self.row(target);
    let distance = |column: usize| (offset(column, nodes.len()) - spot.offset).abs();
    (0..nodes.len())
      .min_by(|&a, &b| distance(a).total_cmp(&distance(b)))
      .map(|column| nodes[column].as_str())
  }

  /// The node to select: the first of `wanted` that is a node, else the first node. Callers
  /// pass the current selection, then the active session.
  pub fn pick<'a>(&self, wanted: impl IntoIterator<Item = &'a str>) -> Option<String> {
    wanted
      .into_iter()
      .find(|address| self.nodes().any(|node| node == *address))
      .or_else(|| self.nodes().next())
      .map(str::to_string)
  }

  /// The nodes of `row`; the row after the last is the unconnected one.
  fn row(&self, row: usize) -> &[String] {
    self.rows.get(row).unwrap_or(&self.unconnected)
  }
}

/// What a node is called: what its sidebar row reads when the row holds only this terminal, else
/// the terminal's own name, and the address when the core doesn't know it.
pub fn node_label(
  layout: &Layout,
  terminals: &Terminals,
  items: &[SidebarItem],
  address: &str,
) -> String {
  match find_row(items, address) {
    Some(entry) if entry.terminals().len() == 1 => entry_label(layout, terminals, entry),
    _ => terminals
      .get(address)
      .map_or_else(|| address.to_string(), display_name),
  }
}

/// What a session says it is doing: the title of its status, else its message.
pub fn activity(terminal: &Terminal) -> Option<&str> {
  let status = terminal.status.as_ref()?;
  [status.title.as_str(), status.msg.as_str()]
    .into_iter()
    .find(|text| !text.is_empty())
}

/// Visits `address`, then the subagents it started, by address, each once.
fn walk<'a>(
  address: &'a str,
  terminals: &'a Terminals,
  seen: &mut HashSet<&'a str>,
  order: &mut Vec<&'a str>,
) {
  if !seen.insert(address) {
    return;
  }
  order.push(address);
  let mut children: Vec<&str> = terminals
    .list()
    .iter()
    .filter(|child| child.parent.as_deref() == Some(address) && !terminals.is_leaving(child))
    .map(|child| child.address.as_str())
    .collect();
  children.sort_unstable();
  for child in children {
    walk(child, terminals, seen, order);
  }
}

/// The node that started `address`, when it is still live and the line can be drawn.
fn line_parent<'a>(
  address: &str,
  nodes: &HashSet<&str>,
  terminals: &'a Terminals,
) -> Option<&'a str> {
  let child = terminals.get(address)?;
  let parent = terminals.get(child.parent.as_deref()?)?;
  let live = parent.state == TerminalState::Live;
  (live && nodes.contains(parent.address.as_str())).then_some(parent.address.as_str())
}

/// How many lines lead up from `address` to a node with none above it. `limit` stops a loop of
/// sessions that each name the next as their parent.
fn depth_of<'a>(
  address: &'a str,
  limit: usize,
  parent_of: impl Fn(&str) -> Option<&'a str>,
) -> usize {
  let mut depth = 0;
  let mut current = address;
  while let Some(parent) = parent_of(current) {
    depth += 1;
    if depth >= limit {
      break;
    }
    current = parent;
  }
  depth
}

/// Where column `column` of a row of `len` nodes sits from the row's middle, in node widths.
fn offset(column: usize, len: usize) -> f32 {
  column as f32 - (len - 1) as f32 / 2.0
}

#[cfg(test)]
mod tests;
