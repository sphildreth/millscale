//! Desktop notifications for long/failed operations (MS-34).
//!
//! The call is fire-and-forget on a detached thread and uses the session bus
//! `org.freedesktop.Notifications` service. A missing bus or notification
//! daemon is not an error: the status line/report still carries the result.
//! Notification text is bounded and contains only the operation summary, never
//! file contents or credentials.

use std::collections::HashMap;

const MAX_SUMMARY: usize = 120;
const MAX_BODY: usize = 400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Urgency {
    Normal = 1,
    Critical = 2,
}

/// Queue a desktop notification. Returns whether a session bus was available
/// to attempt it; delivery itself is asynchronous.
pub fn send(summary: &str, body: &str, urgency: Urgency) -> bool {
    if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() {
        return false;
    }
    let summary = clip(summary, MAX_SUMMARY);
    let body = clip(body, MAX_BODY);
    std::thread::Builder::new()
        .name("ms-notify".into())
        .spawn(move || {
            let _ = zbus::block_on(async move {
                let conn = zbus::Connection::session().await?;
                let mut hints: HashMap<String, zbus::OwnedVariant> = HashMap::new();
                hints.insert("urgency".into(), zbus::OwnedVariant::from(urgency as u8));
                conn.call_method(
                    Some("org.freedesktop.Notifications"),
                    "/org/freedesktop/Notifications",
                    Some("org.freedesktop.Notifications"),
                    "Notify",
                    &(
                        "Millscale",
                        0u32,
                        "millscale",
                        summary,
                        body,
                        Vec::<String>::new(),
                        hints,
                        5000i32,
                    ),
                )
                .await
            });
        })
        .is_ok()
}

fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notification_text_is_bounded_without_splitting_a_char() {
        let clipped = clip("é".repeat(500).as_str(), 20);
        assert_eq!(clipped.chars().count(), 20);
        assert!(clipped.ends_with('…'));
        assert_eq!(clip("short", 20), "short");
    }

    #[test]
    fn no_session_bus_reports_unavailable() {
        let saved = std::env::var_os("DBUS_SESSION_BUS_ADDRESS");
        unsafe { std::env::remove_var("DBUS_SESSION_BUS_ADDRESS") };
        assert!(!send("Operation complete", "2 items", Urgency::Normal));
        unsafe {
            if let Some(v) = saved {
                std::env::set_var("DBUS_SESSION_BUS_ADDRESS", v);
            }
        }
    }
}
