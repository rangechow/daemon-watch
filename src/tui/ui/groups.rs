//! Display declared group memberships from the same snapshot used for @group filtering.
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct GroupLabels {
    by_service: BTreeMap<String, String>,
    pub(super) width: u16,
}

impl GroupLabels {
    pub(super) fn new(groups: &Value) -> Self {
        let mut labels = Self::default();
        // Only explicit members confer membership, never phase dependencies or implicit @all.
        let ordered: BTreeMap<_, _> = groups.as_object().into_iter().flatten().collect();
        for (name, group) in ordered {
            for id in group["members"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                let label = labels.by_service.entry(id.to_owned()).or_default();
                if !label.is_empty() {
                    label.push_str(", ");
                }
                label.push('@');
                label.push_str(name);
                // Group IDs are ASCII. Reserve enough for the heading and cap wide lists.
                labels.width = labels.width.max(label.len().clamp(5, 24) as u16);
            }
        }
        labels
    }

    pub(super) fn get(&self, id: &str) -> &str {
        self.by_service.get(id).map(String::as_str).unwrap_or("-")
    }
}

pub(super) fn compact(label: &str, width: u16) -> String {
    let width = usize::from(width);
    if label.len() <= width {
        return label.into();
    }
    let Some((first, rest)) = label.split_once(", ") else {
        return crate::util::truncate_str(label, width - 1);
    };
    let others = rest.split(", ").count();
    let suffix = format!(" +{others}");
    let room = width.saturating_sub(suffix.len());
    if room < 3 {
        return format!("+{}", others + 1);
    }
    // Prefer a complete name over an ambiguous prefix when another group fits.
    if let Some(name) = label.split(", ").find(|name| name.len() <= room) {
        return format!("{name}{suffix}");
    }
    format!("{}{suffix}", crate::util::truncate_str(first, room - 1))
}
