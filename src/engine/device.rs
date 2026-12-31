//! Device names and remembered devices.
//!
//! A name is only what a device says about itself, so it stays marked as new until it is stored
//! with a remembered device, which then keeps it.

use super::*;

/// Long enough for a real device name, short enough to leave a mark after it visible.
const NAME_LIMIT: usize = 40;
/// Bytes of a name that the address lookup reads after the device ID.
pub(super) const NAME_BYTES: usize = NAME_LIMIT * 4;

/// The other device as this one can honestly describe it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub id: EndpointId,
    /// Absent when the device told us nothing, as older versions do.
    pub name: Option<String>,
    /// Not remembered here.
    pub new: bool,
    /// The name is the one stored with this remembered device.
    pub confirmed: bool,
    /// Another remembered device is stored under the same name.
    pub namesake: bool,
}

impl Device {
    pub fn name(&self) -> String {
        self.name.clone().unwrap_or_else(|| short_id(self.id))
    }

    /// Only a claimed name is marked; an ID claims nothing.
    pub fn label(&self) -> String {
        match &self.name {
            None => self.name(),
            Some(_) if !self.confirmed => marked(self.name(), true),
            Some(_) if self.namesake => told_apart(&self.name(), &self.id.to_string()),
            Some(_) => self.name(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remembered {
    pub id: String,
    /// The name to store again or send under. Absent when only discovery or nothing names it.
    pub name: Option<String>,
    pub label: String,
    /// Present for a device this one can send to without discovering it.
    pub route: Option<String>,
}

/// Devices of one model share a name, so part of the ID tells them apart.
fn told_apart(label: &str, id: &str) -> String {
    format!("{label} ({})", id.get(..12).unwrap_or(id))
}

fn marked(name: String, new: bool) -> String {
    if new { format!("{name} (new)") } else { name }
}

/// Makes a claimed name safe to show: one short line that cannot reorder or hide the text after it.
pub(super) fn clean(name: &str) -> Option<String> {
    let visible: String = name
        .chars()
        .filter(|c| {
            !matches!(c, '\u{061c}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
                | '\u{2060}'..='\u{2069}' | '\u{feff}')
        })
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let line = visible.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = line.chars().take(NAME_LIMIT).collect();
    let short = short.trim_end();
    (!short.is_empty()).then(|| short.to_owned())
}

/// A table of its own, so an older version still reads and writes `trusted`.
pub(super) fn initialize(db: &Database) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS device_names (id TEXT PRIMARY KEY, name TEXT NOT NULL);",
    )?;
    Ok(())
}

impl Engine {
    /// The name this device gives to others.
    pub fn own_name(&self) -> Option<String> {
        self.name.lock().unwrap().as_deref().and_then(clean)
    }

    fn stored_name(&self, id: EndpointId) -> Option<String> {
        self.db
            .lock()
            .unwrap()
            .query_row(
                "SELECT name FROM device_names WHERE id=?",
                [id.to_string()],
                |row| row.get(0),
            )
            .ok()
    }

    pub(super) fn nearby_name(&self, id: EndpointId) -> Option<String> {
        let view = self.view.lock().unwrap();
        view.nearby
            .values()
            .find(|peer| peer.addr.id == id)
            .and_then(|peer| clean(&peer.name))
    }

    /// `claimed` is what the device itself, or an invitation for it, says it is called.
    pub fn identify(&self, id: EndpointId, claimed: Option<&str>) -> Device {
        let new = !self.trusted(id);
        let stored = if new { None } else { self.stored_name(id) };
        let confirmed = stored.is_some();
        let namesake = stored
            .as_deref()
            .is_some_and(|name| self.has_namesake(id, name));
        Device {
            id,
            name: stored
                .or_else(|| claimed.and_then(clean))
                .or_else(|| self.nearby_name(id)),
            new,
            confirmed,
            namesake,
        }
    }

    fn has_namesake(&self, id: EndpointId, name: &str) -> bool {
        self.db
            .lock()
            .unwrap()
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM device_names JOIN trusted USING (id)
                 WHERE name=? AND id<>?)",
                params![name, id.to_string()],
                |row| row.get(0),
            )
            .unwrap_or(false)
    }

    pub fn nearby_label(&self, peer: &Peer) -> String {
        self.identify(peer.addr.id, Some(&peer.name)).label()
    }

    /// A selected nearby device's label once `forgotten` is gone. Discovery may no longer list it,
    /// so this goes by ID; `None` keeps the shown label, which nothing better can replace.
    pub fn label_after_forget(&self, selected: EndpointId, forgotten: &str) -> Option<String> {
        let device = self.identify(selected, None);
        (selected.to_string() == forgotten || device.name.is_some()).then(|| device.label())
    }

    /// The recipient shown after an invitation or address is looked up, and the name to keep.
    pub fn connection(
        &self,
        id: EndpointId,
        claimed: Option<&str>,
        typed_address: Option<&str>,
    ) -> (String, Option<String>) {
        let device = self.identify(id, claimed);
        let label = match (&device.name, typed_address) {
            (None, Some(address)) => address.to_owned(),
            _ => device.label(),
        };
        (label, device.name)
    }

    /// Names a remembered device that has none yet, from what it said over its own connection.
    pub(super) fn learn_name(&self, id: EndpointId, claimed: Option<&str>) -> Result<()> {
        if let Some(name) = claimed.and_then(clean)
            && self.trusted(id)
        {
            self.db.lock().unwrap().execute(
                "INSERT OR IGNORE INTO device_names VALUES(?,?)",
                params![id.to_string(), name],
            )?;
        }
        Ok(())
    }

    pub fn trusted(&self, id: EndpointId) -> bool {
        self.db
            .lock()
            .unwrap()
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM trusted WHERE id=?)",
                [id.to_string()],
                |r| r.get(0),
            )
            .unwrap_or(false)
    }

    fn store(&self, id: EndpointId, name: Option<&str>, route: Option<&str>) -> Result<()> {
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction()?;
        let key = id.to_string();
        tx.execute("INSERT OR IGNORE INTO trusted VALUES(?)", [&key])?;
        if let Some(name) = name.and_then(clean) {
            tx.execute(
                "INSERT OR REPLACE INTO device_names VALUES(?,?)",
                params![key, name],
            )?;
        }
        if let Some(route) = route {
            tx.execute(
                "INSERT OR REPLACE INTO routes VALUES(?,?)",
                params![key, route],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Remembers a sender. The request on screen stops calling it new.
    pub fn remember(&self, device: &Device) -> Result<()> {
        self.store(device.id, device.name.as_deref(), None)?;
        let known = self.identify(device.id, device.name.as_deref());
        self.update(|transfer| transfer.device = known.label());
        Ok(())
    }

    /// Remembers the recipient of the current send, with a way to reach it again.
    pub fn remember_route(&self, addr: &EndpointAddr, name: Option<&str>) -> Result<()> {
        self.store(addr.id, name, Some(&invite(addr)))?;
        let known = self.identify(addr.id, name);
        self.update(|transfer| transfer.device = known.label());
        Ok(())
    }

    pub fn forget(&self, id: &str) -> Result<()> {
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction()?;
        for table in ["trusted", "routes", "device_names"] {
            tx.execute(&format!("DELETE FROM {table} WHERE id=?"), [id])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Every remembered device, including senders this one has no route to.
    pub fn remembered(&self) -> Result<Vec<Remembered>> {
        let rows = {
            let db = self.db.lock().unwrap();
            let mut statement = db.prepare(
                "SELECT trusted.id, device_names.name, routes.route FROM trusted
                 LEFT JOIN device_names ON device_names.id = trusted.id
                 LEFT JOIN routes ON routes.id = trusted.id
                 ORDER BY device_names.name IS NULL, device_names.name, trusted.id",
            )?;
            statement
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, Option<String>>(1)?,
                        r.get::<_, Option<String>>(2)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        let mut devices: Vec<Remembered> = rows
            .into_iter()
            .map(|(id, name, route)| {
                let parsed: Option<EndpointId> = id.parse().ok();
                // Devices remembered before names were stored have only what discovery claims.
                let label = name.clone().unwrap_or_else(|| {
                    parsed
                        .and_then(|id| self.nearby_name(id))
                        .map(|name| marked(name, true))
                        .unwrap_or_else(|| parsed.map_or_else(|| id.clone(), short_id))
                });
                Remembered {
                    id,
                    name,
                    label,
                    route,
                }
            })
            .collect();
        let mut seen = std::collections::HashMap::new();
        for device in &devices {
            *seen.entry(device.label.clone()).or_insert(0) += 1;
        }
        for device in &mut devices {
            if seen[&device.label] > 1 {
                device.label = told_apart(&device.label, &device.id);
            }
        }
        Ok(devices)
    }
}

#[cfg(all(test, not(target_os = "android")))]
mod tests {
    use super::*;

    // A claimed name must not be able to hide its mark.
    #[test]
    fn claimed_names_are_one_short_line_without_direction_overrides() {
        assert_eq!(clean("  Pixel\n9 \u{202e}").as_deref(), Some("Pixel 9"));
        assert_eq!(clean(&"a".repeat(200)), Some("a".repeat(NAME_LIMIT)));
        assert_eq!(clean("\u{200b}\t "), None);
    }
}
