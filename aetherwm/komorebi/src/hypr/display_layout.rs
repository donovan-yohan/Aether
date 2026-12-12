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
pub(crate) struct Rules {
    entries: Vec<Rule>,
    // Native placement is separate from installing the logical default. A
    // cloned/replaced workspace must never inherit a failed placement turn.
    pub(super) pending_placements: Vec<(isize, std::num::NonZeroU64)>,
}

#[derive(Debug)]
struct Rule {
    selector: Selector,
    layout: DefaultLayout,
    columns: Option<usize>,
    // Evidence for retaining an incumbent only; never a discovery input.
    bound_to: Option<isize>,
}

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
            let (name, count) = value.split_once(',').map_or((value.as_str(), None), |(name, count)| {
                (name.trim(), Some(count.trim()))
            });
            let layout = match name.to_ascii_lowercase().as_str() {
                "rows" if count.is_none() => DefaultLayout::Rows,
                "scrolling" => DefaultLayout::Scrolling,
                _ => return Err("expected rows, scrolling or scrolling, N"),
            };
            let columns = count
                .map(str::parse::<std::num::NonZeroUsize>)
                .transpose()
                .map_err(|_| "expected a positive scrolling column count")?
                .map(std::num::NonZeroUsize::get);
            if rules.iter().any(|rule: &Rule| rule.selector == selector) {
                return Err("duplicate display selector");
            }
            rules.push(Rule {
                selector,
                layout,
                columns,
                bound_to: None,
            });
        }
        Ok(Self {
            entries: rules,
            ..Self::default()
        })
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    // Only the reconciler can prove that an old handle has a live successor.
    // Keep the workspace token: refresh still checks the current selection.
    pub(crate) fn rebind_pending_placements(
        &mut self,
        mut survivor: impl FnMut(isize) -> Option<isize>,
    ) {
        self.pending_placements.retain_mut(|(handle, _)| {
            let Some(next) = survivor(*handle) else {
                return false;
            };
            *handle = next;
            true
        });
    }

    pub(super) fn replace_config(&mut self, next: Self) {
        let previous = std::mem::replace(&mut self.entries, next.entries);
        for rule in &mut self.entries {
            rule.bound_to = previous
                .iter()
                .find(|old| old.selector == rule.selector && old.layout == rule.layout && old.columns == rule.columns)
                .and_then(|old| old.bound_to);
        }
    }

    pub(super) fn observe(&mut self, inventory: &[Identity]) {
        if !inventory.is_empty() {
            for rule in &mut self.entries {
                rule.bound_to = rule
                    .selector
                    .unique_match(inventory)
                    .map(|entry| entry.handle);
            }
        }
    }

    pub(super) fn retained_default(
        &self,
        handle: isize,
        device: &str,
        serial: Option<&str>,
        installed: Option<(DefaultLayout, Option<usize>)>,
    ) -> Option<(DefaultLayout, Option<usize>)> {
        installed.filter(|&(layout, columns)| {
            self.entries.iter().any(|rule| {
                rule.bound_to == Some(handle)
                    && rule.layout == layout
                    && rule.columns == columns
                    && match &rule.selector {
                        Selector::Serial(id) => serial == Some(id.as_str()),
                        Selector::Device(id) => device.eq_ignore_ascii_case(id),
                    }
            })
        })
    }

    pub(crate) fn resolve(
        &self,
        inventory: &[Identity],
        handle: isize,
        device: &str,
        serial: Option<&str>,
    ) -> Option<DefaultLayout> {
        self.resolve_options(inventory, handle, device, serial).map(|(layout, _)| layout)
    }

    pub(super) fn resolve_options(
        &self,
        inventory: &[Identity],
        handle: isize,
        device: &str,
        serial: Option<&str>,
    ) -> Option<(DefaultLayout, Option<usize>)> {
        if self.is_empty() {
            return None;
        }
        let entry = current_identity(inventory, handle, device)?;
        let mut layouts = self.entries.iter().filter_map(
            |Rule {
                 selector, layout, columns, ..
             }| {
                // The native model suppresses serials already observed to collide
                // in this process. Do not re-admit one on a later partial topology.
                if matches!(selector, Selector::Serial(key) if serial != Some(key.as_str())) {
                    return None;
                }
                selector
                    .unique_match(inventory)
                    .filter(|matched| std::ptr::eq(*matched, entry))
                    .map(|_| (*layout, *columns))
            },
        );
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrolling_columns_follow_the_display_selector() {
        let inventory = [
            Identity { handle: 5, device: "A".into(), serial: Some("Wide".into()) },
            Identity { handle: 1, device: "B".into(), serial: None },
        ];
        let mut rules = Rules::parse(&[
            (format!("{PREFIX}serial:Wide"), "scrolling, 3".into()),
            (format!("{PREFIX}device:b"), "scrolling, 2".into()),
        ]).unwrap();
        let wide = Some((DefaultLayout::Scrolling, Some(3)));
        assert_eq!(rules.resolve_options(&inventory, 5, "A", Some("Wide")), wide);
        assert_eq!(rules.resolve_options(&inventory, 1, "B", None), Some((DefaultLayout::Scrolling, Some(2))));
        assert_eq!(rules.resolve_options(&inventory, 5, "B", None), None);
        rules.observe(&inventory);
        assert_eq!(rules.retained_default(5, "A", Some("Wide"), wide), wide);
        rules.replace_config(Rules::parse(&[(format!("{PREFIX}serial:Wide"), "scrolling, 4".into())]).unwrap());
        assert_eq!(rules.retained_default(5, "A", Some("Wide"), wide), None);
        for value in ["scrolling, 0", "rows, 2", "scrolling, next", "scrolling, 2, 3"] {
            assert!(Rules::parse(&[(format!("{PREFIX}device:b"), value.into())]).is_err());
        }
    }
}
