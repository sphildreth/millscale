//! AccessKit snapshot for the custom-painted GUI (MS-32).
//!
//! The interface is drawn by Millscale rather than native widgets, so it has no
//! implicit accessibility tree. This module builds an explicit AccessKit tree
//! from a small snapshot: the window, sidebar, each visible pane/list, its
//! visible rows (bounded), the focused row, the status line and any open
//! dialog. The Linux adapter publishes that tree over AT-SPI; Orca reads it as
//! a normal application.
//!
//! The tree is intentionally a projection, not a second model: row text comes
//! from the same listing the renderer uses, and focus follows the app cursor.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use accesskit::{
    Action, ActionHandler, ActionRequest, ActivationHandler, DeactivationHandler, Node, NodeId,
    Rect, Role, TreeId, TreeInfo, TreeUpdate,
};
use nexaccess_unix::Adapter;

/// Maximum rows published per pane. A 100k listing must not create 100k D-Bus
/// nodes; assistive technology can navigate the visible window and use the
/// app's own navigation for more.
pub const MAX_ROWS: usize = 256;

pub struct Snapshot {
    pub title: String,
    pub status: String,
    pub sidebar: Vec<String>,
    pub panes: Vec<PaneSnapshot>,
    pub active_pane: usize,
    /// Read-only lists that are not the main pane (ancestor columns, groups).
    pub side_lists: Vec<PaneSnapshot>,
    pub dialog: Option<DialogSnapshot>,
}

pub struct PaneSnapshot {
    pub label: String,
    pub rows: Vec<RowSnapshot>,
    pub selected: usize,
}

pub struct RowSnapshot {
    pub name: String,
    pub selected: bool,
}

pub struct DialogSnapshot {
    pub title: String,
    pub detail: String,
}

const WINDOW: NodeId = NodeId(0);
const SIDEBAR: NodeId = NodeId(1);
const STATUS: NodeId = NodeId(2);
const DIALOG: NodeId = NodeId(3);
const PANE_BASE: u64 = 100;
const ROW_BASE: u64 = 10_000;
const SIDE_BASE: u64 = 50_000;
const SIDE_ROW_BASE: u64 = 60_000;

/// A user action requested by assistive technology.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    FocusPane(usize),
    FocusRow(usize, usize),
    ClickRow(usize, usize),
}

/// A decoded tree target: pane index within the visible leaves, or a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Pane(usize),
    Row(usize, usize),
}

pub fn target(id: NodeId) -> Option<Target> {
    let n = id.0;
    if (PANE_BASE..PANE_BASE + 100).contains(&n) {
        return Some(Target::Pane((n - PANE_BASE) as usize));
    }
    if n >= ROW_BASE + 1_000 {
        let rel = n - ROW_BASE;
        let pane = (rel / 1_000) as usize - 1;
        let row = (rel % 1_000) as usize;
        return Some(Target::Row(pane, row));
    }
    None
}

/// Decode a row/action target to the visible pane and row index.
fn row_or_pane(id: NodeId) -> Option<Target> {
    target(id)
}

/// Publishes snapshots over the AT-SPI bus through the AccessKit adapter.
pub struct Service {
    adapter: Adapter,
    latest: Arc<Mutex<Option<TreeUpdate>>>,
}

impl Service {
    pub fn new() -> (Self, Receiver<Request>) {
        let latest = Arc::new(Mutex::new(None));
        let (tx, rx) = channel();
        let adapter = Adapter::new(
            Activation {
                latest: latest.clone(),
            },
            Actions(tx),
            NoDeactivation,
        );
        (Self { adapter, latest }, rx)
    }

    pub fn update(&mut self, snapshot: &Snapshot) {
        let update = build(snapshot);
        if let Ok(mut slot) = self.latest.lock() {
            *slot = Some(update.clone());
        }
        self.adapter.update_if_active(|| update);
    }

    pub fn set_bounds(&mut self, width: u16, height: u16) {
        let rect = Rect {
            x0: 0.0,
            y0: 0.0,
            x1: width as f64,
            y1: height as f64,
        };
        self.adapter.set_root_window_bounds(rect, rect);
    }
}

struct Activation {
    latest: Arc<Mutex<Option<TreeUpdate>>>,
}

impl ActivationHandler for Activation {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        self.latest.lock().ok()?.clone()
    }
}

struct Actions(Sender<Request>);

impl ActionHandler for Actions {
    fn do_action(&mut self, request: ActionRequest) {
        let Some(target) = row_or_pane(request.target_node) else {
            return;
        };
        let req = match (request.action, target) {
            (Action::Focus, Target::Pane(p)) => Request::FocusPane(p),
            (Action::Focus, Target::Row(p, r)) => Request::FocusRow(p, r),
            (Action::Click, Target::Row(p, r)) => Request::ClickRow(p, r),
            _ => return,
        };
        let _ = self.0.send(req);
    }
}

struct NoDeactivation;
impl DeactivationHandler for NoDeactivation {
    fn deactivate_accessibility(&mut self) {}
}

pub fn build(s: &Snapshot) -> TreeUpdate {
    let mut nodes = Vec::new();
    let mut window = Node::new(Role::Window);
    window.set_label(s.title.clone());
    let mut children = vec![SIDEBAR, STATUS];
    if s.dialog.is_some() {
        children.push(DIALOG);
    }

    let mut sidebar = Node::new(Role::List);
    sidebar.set_label("Sidebar");
    let sidebar_children: Vec<NodeId> = s
        .sidebar
        .iter()
        .take(MAX_ROWS)
        .enumerate()
        .map(|(i, label)| {
            let id = NodeId(ROW_BASE + i as u64);
            let mut row = Node::new(Role::ListItem);
            row.set_label(label.clone());
            nodes.push((id, row));
            id
        })
        .collect();
    sidebar.set_children(sidebar_children);
    nodes.push((SIDEBAR, sidebar));

    let mut focus = WINDOW;
    for (pi, pane) in s.panes.iter().enumerate() {
        let pane_id = NodeId(PANE_BASE + pi as u64);
        children.push(pane_id);
        let mut node = Node::new(Role::List);
        node.set_label(pane.label.clone());
        node.add_action(Action::Focus);
        let mut row_ids = Vec::new();
        for (ri, row) in pane.rows.iter().take(MAX_ROWS).enumerate() {
            let id = NodeId(ROW_BASE + 1_000 * (pi as u64 + 1) + ri as u64);
            let mut r = Node::new(Role::ListItem);
            r.set_label(row.name.clone());
            r.set_selected(row.selected);
            r.add_action(Action::Focus);
            r.add_action(Action::Click);
            nodes.push((id, r));
            row_ids.push(id);
        }
        node.set_children(row_ids.clone());
        if pi == s.active_pane {
            focus = row_ids
                .get(pane.selected.min(row_ids.len().saturating_sub(1)))
                .copied()
                .unwrap_or(pane_id);
        }
        nodes.push((pane_id, node));
    }

    let mut status = Node::new(Role::Status);
    status.set_label(s.status.clone());
    nodes.push((STATUS, status));

    for (si, side) in s.side_lists.iter().enumerate() {
        let id = NodeId(SIDE_BASE + si as u64);
        children.push(id);
        let mut node = Node::new(Role::List);
        node.set_label(side.label.clone());
        let mut row_ids = Vec::new();
        for (ri, row) in side.rows.iter().take(MAX_ROWS).enumerate() {
            let rid = NodeId(SIDE_ROW_BASE + 1_000 * (si as u64 + 1) + ri as u64);
            let mut r = Node::new(Role::ListItem);
            r.set_label(row.name.clone());
            nodes.push((rid, r));
            row_ids.push(rid);
        }
        node.set_children(row_ids);
        nodes.push((id, node));
    }
    if let Some(dialog) = &s.dialog {
        let mut node = Node::new(Role::Dialog);
        node.set_label(dialog.title.clone());
        node.set_description(dialog.detail.clone());
        nodes.push((DIALOG, node));
        focus = DIALOG;
    }

    window.set_children(children);
    nodes.push((WINDOW, window));

    TreeUpdate {
        nodes,
        tree: Some(TreeInfo::new(WINDOW)),
        tree_id: TreeId::ROOT,
        focus,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Snapshot {
        Snapshot {
            title: "Millscale".into(),
            status: "3 items".into(),
            sidebar: vec!["Home".into(), "Trash".into()],
            panes: vec![PaneSnapshot {
                label: "Left pane: /tmp".into(),
                rows: vec![
                    RowSnapshot {
                        name: "a.txt".into(),
                        selected: true,
                    },
                    RowSnapshot {
                        name: "b.txt".into(),
                        selected: false,
                    },
                ],
                selected: 0,
            }],
            active_pane: 0,
            side_lists: vec![],
            dialog: None,
        }
    }

    #[test]
    fn tree_exposes_window_sidebar_pane_rows_and_status() {
        let update = build(&sample());
        assert_eq!(update.tree.as_ref().unwrap().root, WINDOW);
        let node = |id| {
            update
                .nodes
                .iter()
                .find(|(n, _)| *n == id)
                .unwrap()
                .1
                .clone()
        };
        assert_eq!(node(WINDOW).role(), Role::Window);
        assert_eq!(node(SIDEBAR).label(), Some("Sidebar"));
        assert_eq!(node(STATUS).label(), Some("3 items"));
        let pane_id = NodeId(PANE_BASE);
        let pane = node(pane_id);
        assert_eq!(pane.role(), Role::List);
        let row = node(NodeId(ROW_BASE + 1_000));
        assert_eq!(row.label(), Some("a.txt"));
        assert_eq!(row.is_selected(), Some(true));
        assert!(row.supports_action(Action::Focus));
        assert!(row.supports_action(Action::Click));
        assert_eq!(update.focus, NodeId(ROW_BASE + 1_000));
    }

    #[test]
    fn dialog_becomes_the_focused_node() {
        let mut s = sample();
        s.dialog = Some(DialogSnapshot {
            title: "Confirm".into(),
            detail: "Delete 2 items".into(),
        });
        let update = build(&s);
        assert_eq!(update.focus, DIALOG);
        let dialog = update
            .nodes
            .iter()
            .find(|(id, _)| *id == DIALOG)
            .unwrap()
            .1
            .clone();
        assert_eq!(dialog.role(), Role::Dialog);
        assert_eq!(dialog.label(), Some("Confirm"));
    }

    #[test]
    fn side_lists_get_their_own_read_only_nodes() {
        let mut s = sample();
        s.side_lists = vec![PaneSnapshot {
            label: "Ancestor: /tmp".into(),
            rows: vec![RowSnapshot {
                name: "parent-item".into(),
                selected: false,
            }],
            selected: 0,
        }];
        let update = build(&s);
        let side = update
            .nodes
            .iter()
            .find(|(id, _)| *id == NodeId(SIDE_BASE))
            .unwrap()
            .1
            .clone();
        assert_eq!(side.role(), Role::List);
        assert_eq!(side.label(), Some("Ancestor: /tmp"));
        let row = update
            .nodes
            .iter()
            .find(|(id, _)| *id == NodeId(SIDE_ROW_BASE + 1_000))
            .unwrap()
            .1
            .clone();
        assert_eq!(row.label(), Some("parent-item"));
    }

    #[test]
    fn row_count_is_bounded() {
        let mut s = sample();
        s.panes[0].rows = (0..MAX_ROWS * 2)
            .map(|i| RowSnapshot {
                name: format!("row{i}"),
                selected: i == 0,
            })
            .collect();
        let update = build(&s);
        assert!(update.nodes.len() < MAX_ROWS * 2 + 10);
    }
}
