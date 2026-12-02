use crate::core::{DefaultLayout, Layout};

pub(super) const PREFIX: &str = "aether:display_layout:";

#[derive(Debug)]
pub(crate) struct Identity {
    pub(crate) handle: isize,
    pub(crate) device: String,
    pub(crate) serial: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
enum Selector {
    Serial(String),
    Device(String),
}

pub(crate) fn stable_id(id: &str) -> bool {
    !id.trim().is_empty() && !id.eq_ignore_ascii_case("UNKNOWN")
}

impl Selector {
    fn matches(&self, identity: &Identity) -> bool {
        match self {
            Self::Serial(id) => identity.serial.as_ref() == Some(id),
            Self::Device(id) => identity.device.eq_ignore_ascii_case(id),
        }
    }

    fn unique_match<'a>(&self, inventory: &'a [Identity]) -> Option<&'a Identity> {
        let mut matches = inventory.iter().filter(|entry| self.matches(entry));
        let matched = matches.next()?;
        matches.next().is_none().then_some(matched)
    }
}

fn current_identity<'a>(
    inventory: &'a [Identity],
    handle: isize,
    device: &str,
) -> Option<&'a Identity> {
    let mut entries = inventory.iter().filter(|entry| entry.handle == handle);
    let entry = entries.next()?;
    (entries.next().is_none() && entry.device.eq_ignore_ascii_case(device)).then_some(entry)
}

#[derive(Debug, Default)]
pub(crate) struct Rules(Vec<(Selector, DefaultLayout)>);

impl Rules {
    pub(super) fn parse(entries: &[(String, String)]) -> Result<Self, &'static str> {
        let mut rules = Vec::new();
        for (key, value) in entries {
            // Only the selector-kind delimiter is structural. IDs may contain colons.
            let (kind, id) = key
                .strip_prefix(PREFIX)
                .and_then(|key| key.split_once(':'))
                .filter(|(_, id)| stable_id(id) && *id == id.trim())
                .ok_or("expected serial:<serial_number_id> or device:<device_id>")?;
            let selector = match kind {
                "serial" => Selector::Serial(id.to_owned()),
                "device" => Selector::Device(id.to_ascii_lowercase()),
                _ => return Err("expected serial:<serial_number_id> or device:<device_id>"),
            };
            let layout = match value.to_ascii_lowercase().as_str() {
                "rows" => DefaultLayout::Rows,
                "scrolling" => DefaultLayout::Scrolling,
                _ => return Err("expected rows or scrolling"),
            };
            if rules.iter().any(|(existing, _)| *existing == selector) {
                return Err("duplicate display selector");
            }
            rules.push((selector, layout));
        }
        Ok(Self(rules))
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn resolve(
        &self,
        inventory: &[Identity],
        handle: isize,
        device: &str,
        serial: Option<&str>,
    ) -> Option<DefaultLayout> {
        if self.is_empty() {
            return None;
        }
        let entry = current_identity(inventory, handle, device)?;
        let mut layouts = self.0.iter().filter_map(|(selector, layout)| {
            // The native model suppresses serials already observed to collide
            // in this process. Do not re-admit one on a later partial topology.
            if matches!(selector, Selector::Serial(key) if serial != Some(key.as_str())) {
                return None;
            }
            selector
                .unique_match(inventory)
                .filter(|matched| std::ptr::eq(*matched, entry))
                .map(|_| *layout)
        });
        let layout = layouts.next()?;
        layouts.all(|other| other == layout).then_some(layout)
    }
}

// The cache's lookup key is a hint, not proof that a cached layout belongs to
// this display. A missing serial is never a match; a device match cannot
// contradict two known serials. Check uniqueness in the raw attached inventory.
pub(crate) fn same_cached_display(
    inventory: &[Identity],
    handle: isize,
    device: &str,
    serial: Option<&str>,
    cached_device: &str,
    cached_serial: Option<&str>,
) -> bool {
    let Some(entry) = current_identity(inventory, handle, device) else {
        return false;
    };
    if let Some(cached_serial) = cached_serial.filter(|serial| stable_id(serial)) {
        if let Some(observed) = entry.serial.as_deref().filter(|serial| stable_id(serial)) {
            if observed != cached_serial {
                return false;
            }
            if Some(cached_serial) == serial
                && Selector::Serial(cached_serial.to_owned())
                    .unique_match(inventory)
                    .is_some_and(|matched| std::ptr::eq(matched, entry))
            {
                return true;
            }
        } else if inventory
            .iter()
            .any(|other| other.serial.as_deref() == Some(cached_serial))
        {
            // The known serial is on another currently attached display. An
            // observation with no serial cannot take that owner's old path.
            return false;
        }
    }
    stable_id(cached_device)
        && Selector::Device(cached_device.to_owned())
            .unique_match(inventory)
            .is_some_and(|matched| std::ptr::eq(matched, entry))
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) enum WorkspaceLayoutSource {
    #[default]
    Inherited,
    DisplayDefault {
        fallback: Layout,
    },
    Explicit,
}
