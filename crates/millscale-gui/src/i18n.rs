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
        "qps" => "ar",
        "ar" => "he",
        _ => "en",
    }
}

pub fn items(code: &str, n: usize) -> String {
    match normalize(code) {
        "de" => format!("{n} {}", if n == 1 { "Element" } else { "Elemente" }),
        _ => format!("{n} {}", if n == 1 { "item" } else { "items" }),
    }
}

pub fn selected(code: &str, n: usize) -> String {
    match normalize(code) {
        "de" => format!("{n} ausgewählt"),
        _ => format!("{n} selected"),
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

        "Start location" => "Startort",
        "Where new windows open" => "Wo neue Fenster öffnen",
        "Restore session" => "Sitzung wiederherstellen",
        "Reopen tabs, panes and layout on launch" => {
            "Tabs, Bereiche und Layout beim Start wiederherstellen"
        }
        "Show hidden files" => "Versteckte Dateien anzeigen",
        "Include dotfiles in listings" => "Punktdateien in Listen anzeigen",
        "Sidebar" => "Seitenleiste",
        "Expanded, icon rail or hidden" => "Erweitert, Symbolleiste oder ausgeblendet",
        "F-key strip" => "Funktionstastenleiste",
        "Show the clickable function-key strip" => "Anklickbare Funktionstastenleiste anzeigen",
        "Trash in sidebar" => "Papierkorb in der Seitenleiste",
        "Show the Trash location" => "Papierkorbort anzeigen",
        "Network in sidebar" => "Netzwerk in der Seitenleiste",
        "Show mounted network locations" => "Eingebundene Netzwerkorte anzeigen",
        "Delete key" => "Entf-Taste",
        "Move to Trash or delete permanently; Shift+Delete is always permanent" => {
            "In den Papierkorb verschieben oder endgültig löschen; Umschalt+Entf löscht immer endgültig"
        }
        "Confirm operations" => "Vorgänge bestätigen",
        "Show the extra confirmation dialog before a file change starts" => {
            "Zusätzlichen Bestätigungsdialog vor Dateiänderungen anzeigen"
        }
        "Desktop notifications" => "Desktop-Benachrichtigungen",
        "Notify when a long or failed file operation finishes" => {
            "Bei langen oder fehlgeschlagenen Dateivorgängen benachrichtigen"
        }
        "Density" => "Dichte",
        "Row height in detailed listings" => "Zeilenhöhe in detaillierten Listen",
        "Text size" => "Textgröße",
        "UI text scale" => "Skalierung der Oberflächentexte",
        "Theme" => "Farbschema",
        "Semantic palette; applies immediately and persists" => {
            "Semantische Palette; wirkt sofort und bleibt gespeichert"
        }
        "Default thumbnail preset" => "Standard-Miniaturvorgabe",
        "Preset used for new tabs; the active tab updates immediately" => {
            "Vorgabe für neue Tabs; der aktive Tab aktualisiert sich sofort"
        }
        "Display scale" => "Anzeigeskalierung",
        "Physical pixels per logical pixel for thumbnail requests" => {
            "Physische Pixel pro logischem Pixel für Miniaturanforderungen"
        }
        "Small preset" => "Kleine Vorgabe",
        "Logical image box, for example 112×84" => "Logisches Bildfeld, zum Beispiel 112×84",
        "Medium preset" => "Mittlere Vorgabe",
        "Logical image box, for example 150×112" => "Logisches Bildfeld, zum Beispiel 150×112",
        "Large preset" => "Große Vorgabe",
        "Logical image box" => "Logisches Bildfeld",
        "Extra-large preset" => "Sehr große Vorgabe",
        "XXL preset" => "XXL-Vorgabe",
        "Logical image box for 4K and ultrawide displays" => {
            "Logisches Bildfeld für 4K- und Ultrawide-Displays"
        }
        "Window placement" => "Fensterplatzierung",
        "Restore, primary display or window-manager placement" => {
            "Wiederherstellen, Hauptdisplay oder Fenstermanager"
        }
        "Drag-out move" => "Ziehen zum Verschieben",
        "What happens to your originals when another app accepts a drag as a move" => {
            "Was mit den Originalen geschieht, wenn eine andere App das Ziehen als Verschieben annimmt"
        }
        "Terminal" => "Terminal",
        "Detected automatically; click to set an absolute executable" => {
            "Automatisch erkannt; klicken, um eine absolute ausführbare Datei zu setzen"
        }
        "Mouse back button" => "Maustaste zurück",
        "Click, then press a side button; Esc cancels" => {
            "Klicken, dann Seitentaste drücken; Esc bricht ab"
        }
        "Mouse forward button" => "Maustaste vorwärts",
        "Default layout" => "Standardlayout",
        "Layout used for new sessions" => "Layout für neue Sitzungen",
        "Folders first" => "Ordner zuerst",
        "Default for new tabs; toggle per tab from the sort control" => {
            "Standard für neue Tabs; pro Tab über die Sortiersteuerung umschaltbar"
        }
        "Reset divider positions" => "Trenner zurücksetzen",
        "Restore equal splits" => "Gleiche Aufteilungen wiederherstellen",
        "Keyboard shortcuts" => "Tastenkürzel",
        "Profiles, search and shortcut editing" => "Profile, Suche und Kürzelbearbeitung",
        "Image thumbnails" => "Bildminiaturen",
        "Decode still images in galleries and Quick Look" => {
            "Standbilder in Galerien und Quick Look dekodieren"
        }
        "Video thumbnails" => "Videominiaturen",
        "Decode one representative frame per video" => {
            "Ein repräsentatives Bild pro Video dekodieren"
        }
        "Representative frame" => "Repräsentatives Bild",
        "Position sampled from the video timeline" => "Position aus der Video-Zeitleiste",
        "Prefetch rows" => "Vorausladende Zeilen",
        "Rows decoded outside the viewport" => {
            "Zeilen außerhalb des sichtbaren Bereichs dekodieren"
        }
        "Decoder workers" => "Dekodier-Worker",
        "Isolated processes; applies after restart" => "Isolierte Prozesse; wirkt nach Neustart",
        "Metadata workers" => "Metadaten-Worker",
        "Applies after restart" => "Wirkt nach Neustart",
        "Worker memory ceiling" => "Speichergrenze der Worker",
        "Hard aggregate RLIMIT_AS across decoders; restart required" => {
            "Harte RLIMIT_AS-Grenze über alle Decoder; Neustart erforderlich"
        }
        "Thumbnail cache" => "Miniatur-Cache",
        "Disk budget in MiB; applies after restart" => "Speicherplatz in MiB; wirkt nach Neustart",
        "Diagnostics panel" => "Diagnosepanel",
        "Show measured engine activity" => "Gemessene Engine-Aktivität anzeigen",

        "Open" => "Öffnen",
        "Parent directory" => "Übergeordneter Ordner",
        "Home directory" => "Persönlicher Ordner",
        "Go to path" => "Pfad öffnen",
        "Filter" => "Filtern",
        "Find files…" => "Dateien suchen…",
        "Refresh" => "Aktualisieren",
        "Rename" => "Umbenennen",
        "New folder" => "Neuer Ordner",
        "Duplicate" => "Duplizieren",
        "Move to trash" => "In den Papierkorb",
        "Delete permanently" => "Endgültig löschen",
        "Copy" => "Kopieren",
        "Cut" => "Ausschneiden",
        "Paste" => "Einfügen",
        "Select all" => "Alles auswählen",
        "Quick Look" => "Schnellansicht",
        "Viewer" => "Betrachter",
        "Properties" => "Eigenschaften",
        "About Millscale" => "Über Millscale",
        "Open with…" => "Öffnen mit…",
        "Open externally" => "Extern öffnen",
        "Copy path" => "Pfad kopieren",
        "Open Trash" => "Papierkorb öffnen",
        "Empty Trash" => "Papierkorb leeren",
        "New file…" => "Neue Datei…",
        "Create link…" => "Link erstellen…",
        "Change permissions…" => "Berechtigungen ändern…",
        "Compress to ZIP…" => "Als ZIP komprimieren…",
        "Extract archive…" => "Archiv entpacken…",
        "Open bookmark in new tab" => "Lesezeichen in neuem Tab öffnen",
        "Connect to Server…" => "Mit Server verbinden…",
        "Single pane" => "Ein Bereich",
        "Two panes side by side" => "Zwei Bereiche nebeneinander",
        "Three panes" => "Drei Bereiche",
        "Four-pane grid" => "Vier-Bereiche-Raster",
        "Two panes stacked" => "Zwei Bereiche gestapelt",

        "Navigation" => "Navigation",
        "File operations" => "Dateivorgänge",
        "Clipboard" => "Zwischenablage",
        "Selection" => "Auswahl",
        "Preview and viewing" => "Vorschau und Anzeige",
        "Panes and layouts" => "Bereiche und Layouts",
        "Tabs and windows" => "Tabs und Fenster",
        "View and sorting" => "Ansicht und Sortierung",
        "Tools" => "Werkzeuge",
        "Application" => "Anwendung",
        "All categories" => "Alle Kategorien",
        "Mouse interactions" => "Mausinteraktionen",
        "selected" => "ausgewählt",
        "filter" => "Filter",
        "scanning…" => "scanne…",

        "Save workspace…" => "Arbeitsbereich speichern…",
        "Restore workspace…" => "Arbeitsbereich wiederherstellen…",
        "Rename workspace…" => "Arbeitsbereich umbenennen…",
        "Delete workspace…" => "Arbeitsbereich löschen…",
        "Swap panes" => "Bereiche tauschen",
        "Synchronize directory" => "Verzeichnis synchronisieren",
        "Next destination pane" => "Nächster Zielbereich",
        "New tab" => "Neuer Tab",
        "Close tab" => "Tab schließen",
        "Next tab" => "Nächster Tab",
        "Previous tab" => "Vorheriger Tab",
        "Reopen closed tab" => "Geschlossenen Tab wieder öffnen",
        "New window" => "Neues Fenster",
        "Thumbnail view" => "Miniaturansicht",
        "Detailed view" => "Detaillierte Ansicht",
        "Column view" => "Spaltenansicht",
        "Tree view" => "Baumansicht",
        "Group by…" => "Gruppieren nach…",
        "Preview pane" => "Vorschaubereich",
        "Hidden files" => "Versteckte Dateien",
        "Increase thumbnail size" => "Miniaturgröße erhöhen",
        "Decrease thumbnail size" => "Miniaturgröße verringern",
        "Reset thumbnail size" => "Miniaturgröße zurücksetzen",
        "Sort by name" => "Nach Name sortieren",
        "Sort by size" => "Nach Größe sortieren",
        "Sort by date" => "Nach Datum sortieren",
        "Sort by type" => "Nach Typ sortieren",
        "Toggle sort direction" => "Sortierrichtung umschalten",
        "Function-key strip" => "Funktionstastenleiste",
        "Terminal here" => "Terminal hier",
        "Menu" => "Menü",
        "Context menu" => "Kontextmenü",
        "Diagnostics" => "Diagnose",
        "Quit" => "Beenden",
        "Dismiss" => "Schließen",

        "Bookmark this folder" => "Lesezeichen für diesen Ordner",
        "Add selected folders to bookmarks" => "Ausgewählte Ordner zu Lesezeichen hinzufügen",
        "Rename bookmark" => "Lesezeichen umbenennen",
        "Remove bookmark" => "Lesezeichen entfernen",
        "Move bookmark up" => "Lesezeichen nach oben",
        "Move bookmark down" => "Lesezeichen nach unten",
        "Import bookmarks" => "Lesezeichen importieren",
        "Discover network shares…" => "Netzwerkfreigaben suchen…",
        "Add network location…" => "Netzwerkort hinzufügen…",
        "Disconnect from Server" => "Verbindung zum Server trennen",
        "Mount device" => "Gerät einbinden",
        "Unmount device" => "Gerät aushängen",
        "Eject device" => "Gerät auswerfen",
        "Remove network location" => "Netzwerkort entfernen",
        "Restore Trash item to…" => "Papierkorbeintrag wiederherstellen nach…",
        "Batch rename…" => "Stapelweise umbenennen…",
        "Change permissions as administrator…" => "Berechtigungen als Administrator ändern…",
        "Change owner as administrator…" => "Eigentümer als Administrator ändern…",
        "Rename as administrator…" => "Als Administrator umbenennen…",
        "Delete as administrator…" => "Als Administrator löschen…",
        "Edit ACL as administrator…" => "ACL als Administrator bearbeiten…",
        "Edit extended attribute…" => "Erweitertes Attribut bearbeiten…",
        "Clean temporary files…" => "Temporäre Dateien bereinigen…",
        "Compress to tar.gz…" => "Als tar.gz komprimieren…",
        "Compress to tar.zst…" => "Als tar.zst komprimieren…",
        "Inspect archive…" => "Archiv prüfen…",
        "Run custom action…" => "Benutzerdefinierte Aktion ausführen…",
        "Edit" => "Bearbeiten",
        "Undo file operation" => "Dateivorgang rückgängig",
        "Redo file operation" => "Dateivorgang wiederholen",
        "Copy filename" => "Dateinamen kopieren",
        "Copy parent path" => "Übergeordneten Pfad kopieren",
        "Copy current directory path" => "Aktuellen Verzeichnispfad kopieren",
        "Toggle selection" => "Auswahl umschalten",
        "Invert selection" => "Auswahl umkehren",

        "Rename item" => "Element umbenennen",
        "Enter a new name. The item stays in its current folder." => {
            "Neuen Namen eingeben. Das Element bleibt im aktuellen Ordner."
        }
        "Create a directory in the active pane." => "Ein Verzeichnis im aktiven Bereich erstellen.",
        "New file" => "Neue Datei",
        "Create an empty file in the active pane." => {
            "Eine leere Datei im aktiven Bereich erstellen."
        }
        "Create link" => "Link erstellen",
        "Create a symbolic link. The target may be absolute or relative to this folder." => {
            "Einen symbolischen Link erstellen. Das Ziel darf absolut oder relativ zu diesem Ordner sein."
        }
        "Permissions" => "Berechtigungen",
        "Octal mode bits, 000–777. Ownership and setuid/setgid are not changed." => {
            "Oktale Modusbits, 000–777. Eigentümer und setuid/setgid werden nicht geändert."
        }
        "Save workspace" => "Arbeitsbereich speichern",
        "A name for the current panes, tabs, histories and view state." => {
            "Ein Name für die aktuellen Bereiche, Tabs, Verläufe und Ansicht."
        }
        "Restore workspace" => "Arbeitsbereich wiederherstellen",
        "Type a saved workspace name. The current workspace is replaced." => {
            "Gespeicherten Arbeitsbereichsnamen eingeben. Der aktuelle wird ersetzt."
        }
        "Delete workspace" => "Arbeitsbereich löschen",
        "Type the saved workspace name to delete. No files are touched." => {
            "Gespeicherten Arbeitsbereichsnamen zum Löschen eingeben. Keine Dateien werden berührt."
        }
        "Rename bookmark label" => "Lesezeichenbeschriftung umbenennen",
        "This changes the label only; the folder is never modified." => {
            "Nur die Beschriftung ändert sich; der Ordner wird nie verändert."
        }
        "Terminal executable" => "Terminalprogramm",
        "Absolute path. Leave empty for automatic detection." => {
            "Absoluter Pfad. Leer lassen für automatische Erkennung."
        }
        "Save search" => "Suche speichern",
        "Name this query; only the criteria are saved, not the results." => {
            "Diese Abfrage benennen; nur die Kriterien werden gespeichert, nicht die Ergebnisse."
        }
        "Create ZIP archive" => "ZIP-Archiv erstellen",
        "Name the archive. The selected items are the sources." => {
            "Archiv benennen. Die ausgewählten Elemente sind die Quellen."
        }
        "Create tar.gz archive" => "tar.gz-Archiv erstellen",
        "Create tar.zst archive" => "tar.zst-Archiv erstellen",
        "Create symlink" => "Symbolischen Link erstellen",
        "Create a symbolic link" => "Einen symbolischen Link erstellen",
        "Type an absolute path or a file:// URI." => {
            "Absoluten Pfad oder eine file://-URI eingeben."
        }
        "Case-insensitive substring over filenames. Leave empty to clear." => {
            "Groß-/Kleinschreibung-unabhängige Teilzeichenfolge über Dateinamen. Leer lassen zum Löschen."
        }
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
        assert_eq!(next("qps"), "ar");
        assert_eq!(next("ar"), "he");
        assert_eq!(next("he"), "en");
    }
}
