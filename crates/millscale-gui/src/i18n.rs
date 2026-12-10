//! Minimal message catalog for the settings screen. The framework is keyed by
//! the English source string so untranslated keys fall through unchanged and a
//! pseudo-locale can expose text-expansion problems.

pub fn normalize(code: &str) -> &'static str {
    match code.split(['_', '-', '.']).next().unwrap_or("") {
        "de" => "de",
        "qps" => "qps",
        "ar" => "ar",
        "he" => "he",
        "fa" => "fa",
        "ur" => "ur",
        _ => "en",
    }
}

pub fn label(code: &str) -> &'static str {
    match normalize(code) {
        "de" => "Deutsch",
        "qps" => "Pseudo",
        "ar" => "العربية",
        "he" => "עברית",
        "fa" => "فارسی",
        "ur" => "اردو",
        _ => "English",
    }
}

pub fn next(code: &str) -> &'static str {
    match normalize(code) {
        "en" => "de",
        "de" => "qps",
        _ => "en",
    }
}

pub fn tr(code: &str, key: &str) -> String {
    match normalize(code) {
        "de" => german(key)
            .map(str::to_string)
            .unwrap_or_else(|| key.to_string()),
        "qps" => format!("[!! {key} !!]"),
        _ => key.to_string(),
    }
}

fn german(key: &str) -> Option<&'static str> {
    Some(match key {
        "General" => "Allgemein",
        "Appearance" => "Darstellung",
        "Thumbnails" => "Miniaturansichten",
        "Panes" => "Bereiche",
        "Desktop" => "Schreibtisch",
        "Keyboard Shortcuts" => "Tastenkürzel",
        "Media" => "Medien",
        "Performance" => "Leistung",
        "Back" => "Zurück",
        "Forward" => "Vorwärts",
        "Parent folder" => "Übergeordneter Ordner",
        "Home folder" => "Persönlicher Ordner",
        "Filter this pane" => "Diesen Bereich filtern",
        "Find files and folders" => "Dateien und Ordner suchen",
        "Detailed list" => "Detaillierte Liste",
        "Thumbnail gallery" => "Miniaturansicht",
        "Layout and panes" => "Layout und Bereiche",
        "Command palette" => "Befehlspalette",
        "Settings" => "Einstellungen",
        "Application menu" => "Anwendungsmenü",
        "Edit path" => "Pfad bearbeiten",
        "idle" => "bereit",
        "working" => "arbeitet",
        "queued" => "in Warteschlange",
        "Startup, navigation and shell elements. Changes take effect immediately." => {
            "Start, Navigation und Oberflächenelemente. Änderungen wirken sofort."
        }
        "Theme, density, text and contrast." => "Farbschema, Dichte, Text und Kontrast.",
        "Thumbnail sizes, cache and decode limits." => {
            "Miniaturgrößen, Zwischenspeicher und Dekodiergrenzen."
        }
        "How panes, tabs and dividers behave." => "Verhalten von Bereichen, Tabs und Trennern.",
        "Desktop integration and external applications." => {
            "Schreibtischintegration und externe Anwendungen."
        }
        "Keyboard navigation, shortcuts and the reference." => {
            "Tastaturnavigation, Kürzel und Referenz."
        }
        "Images, video and animation preferences." => {
            "Einstellungen für Bilder, Video und Animation."
        }
        "Workers, cache budget and benchmarks." => "Worker, Cache-Budget und Messungen.",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_and_pseudo_locale() {
        assert_eq!(tr("en", "General"), "General");
        assert_eq!(tr("de_DE.UTF-8", "General"), "Allgemein");
        assert_eq!(tr("de", "Unknown key"), "Unknown key");
        assert_eq!(tr("qps", "General"), "[!! General !!]");
        assert_eq!(normalize("de-DE"), "de");
        assert_eq!(normalize("ar_EG.UTF-8"), "ar");
        assert_eq!(next("en"), "de");
        assert_eq!(next("de"), "qps");
        assert_eq!(next("qps"), "en");
    }
}
