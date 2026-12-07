//! Dashboard helpers.

use crate::app::{App, Screen};

impl App {
    /// Moves the active server among connected ones (name order).
    pub fn cycle_active(&mut self, d: i32) {
        let mut ids: Vec<(String, String)> = self
            .conns
            .values()
            .map(|c| (c.server.name.clone(), c.server.id.clone()))
            .collect();
        if ids.is_empty() {
            return;
        }
        ids.sort();
        let cur = self
            .active
            .as_ref()
            .and_then(|a| ids.iter().position(|(_, i)| i == a))
            .unwrap_or(0) as i32;
        let next = (cur + d).rem_euclid(ids.len() as i32) as usize;
        self.active = Some(ids[next].1.clone());
    }

    /// Disconnects the active server and returns to the server list.
    pub fn disconnect_active(&mut self) {
        if let Some(id) = self.active.clone() {
            self.disconnect(&id);
            self.goto(Screen::Servers);
        }
    }
}
