#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    De,
    En,
}

impl Lang {
    pub fn from_code(code: &str) -> Self {
        if code.eq_ignore_ascii_case("en") {
            return Self::En;
        }
        Self::De
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::De => "de",
            Self::En => "en",
        }
    }
}

pub fn tr(lang: Lang, key: &'static str) -> &'static str {
    if lang == Lang::De {
        return key;
    }
    match key {
        "Neuer Chat" => "New Chat",
        "Workflows" => "Workflows",
        "Chats durchsuchen …" => "Search chats …",
        "Angeheftet" => "Pinned",
        "Projekte" => "Projects",
        "Chats" => "Chats",
        "Werkzeuge & Mehr" => "Tools & More",
        "Einstellungen" => "Settings",
        "Modelle" => "Models",
        "CLI-Werkzeuge" => "CLI Tools",
        "Allgemein" => "General",
        "Anbieter" => "Providers",
        "Terminal" => "Terminal",
        "Nutzung" => "Usage",
        "Updates" => "Updates",
        "Senden" => "Send",
        "Einreihen" => "Queue",
        "Stoppen" => "Stop",
        "Kopieren" => "Copy",
        "Löschen" => "Delete",
        "Anheften" => "Pin",
        "Lösen" => "Unpin",
        "Schließen" => "Close",
        "Speichern" => "Save",
        "Abbrechen" => "Cancel",
        "Aktualisieren" => "Refresh",
        "Verbinden" => "Connect",
        "Trennen" => "Disconnect",
        "Zulassen" => "Allow",
        "Ablehnen" => "Deny",
        "Widerrufen" => "Revoke",
        "Entfernen" => "Remove",
        "Mit Host verbinden" => "Connect to Host",
        "Dieser PC (Host)" => "This PC (Host)",
        "Direkt (LAN)" => "Direct (LAN)",
        "Relay-Server" => "Relay Server",
        "Passwort (ohne Code)" => "Password (no code)",
        "Code / Popup" => "Code / Popup",
        "Neues 3D-Projekt" => "New 3D Project",
        "Noch keine 3D-Projekte." => "No 3D projects yet.",
        "Drehen" => "Orbit",
        "Verschieben" => "Pan",
        "Vorne" => "Front",
        "Seite" => "Side",
        "Oben" => "Top",
        "Drahtgitter" => "Wireframe",
        "Gitter" => "Grid",
        "Neuer Workflow" => "New Workflow",
        "Importieren" => "Import",
        "Exportieren" => "Export",
        "Ausführen" => "Run",
        "Ordner" => "Files",
        "Agenten & Aufgaben" => "Agents & Tasks",
        "Änderungen" => "Changes",
        "Verlauf kompaktieren" => "Compact History",
        "Gedankengang" => "Reasoning",
        "Denkt nach …" => "Thinking …",
        "Nachricht schreiben …" => "Write a message …",
        "Dunkel" => "Dark",
        "Hell" => "Light",
        "Sprache" => "Language",
        "Akzentfarbe" => "Accent Color",
        "Hardwarebeschleunigung" => "Hardware Acceleration",
        "Auf Updates prüfen" => "Check for Updates",
        "Herunterladen" => "Download",
        "Jetzt neu starten" => "Restart Now",
        "Kopiert" => "Copied",
        "Bild" => "Image",
        "3D-Projekt" => "3D Project",
        "Neues 3D-Projekt erstellen" => "Create New 3D Project",
        "Nach unten" => "Scroll to bottom",
        "Nach oben" => "Move up",
        "Neuer Chat-Tab" => "New chat tab",
        "Tab schließen" => "Close tab",
        "Umbenennen" => "Rename",
        "In Tab öffnen" => "Open in tab",
        "Bearbeiten" => "Edit",
        "Neu generieren" => "Regenerate",
        "Wiederholen" => "Retry",
        "Suche zurücksetzen" => "Reset search",
        "Suche leeren" => "Clear search",
        "Sessions importieren" => "Import sessions",
        "Lokale Modelle" => "Local models",
        "Update bereit" => "Update ready",
        "Update verfügbar" => "Update available",
        "Dateien" => "Files",
        "Agenten" => "Agents",
        "Git" => "Git",
        "Lädt …" => "Loading …",
        "Erneut prüfen" => "Check again",
        "Seitenleiste öffnen" => "Open sidebar",
        "Seitenleiste einblenden" => "Show sidebar",
        "Seitenleiste ausblenden" => "Hide sidebar",
        "Befehlspalette & Schnellwechsel" => "Command palette & quick switcher",
        "Terminal umschalten" => "Toggle terminal",
        "Terminal schließen" => "Close terminal",
        "Terminal neu starten" => "Restart terminal",
        "Ausgabe kopieren" => "Copy output",
        "Einfügen" => "Paste",
        "Leeren" => "Clear",
        "Älter" => "Older",
        "Ältere" => "Older",
        "Ausgeblendet" => "Hidden",
        "Ausgeblendete" => "Hidden",
        "Verwalten" => "Manage",
        "Anbieter einrichten" => "Configure providers",
        "Rückgängig" => "Undo",
        "Zurück zu Chat" => "Back to Chat",
        "Minimieren" => "Minimize",
        "Maximieren" => "Maximize",
        "Befehle & Chats durchsuchen …" => "Search commands & chats …",
        "Datei anhängen" => "Attach file",
        "Verlauf" => "History",
        "Keine Treffer" => "No matches",
        "Workspace als ZIP (Sandbox)" => "Export Workspace as ZIP (Sandbox)",
        "Workspace als ZIP exportieren (Sandbox)" => "Export Workspace as ZIP (Sandbox)",
        "Isoliertes .zip-Archiv in .quorum/exports erstellen" => {
            "Create isolated .zip archive in .quorum/exports"
        }
        "Ziel" => "Goal",
        "Zielmodus" => "Goal Mode",
        "Zielmodus umschalten (/goal)" => "Toggle Goal Mode (/goal)",
        "Aktives Ziel stoppen" => "Stop Active Goal",
        "Laufende Ziel-Schleife im aktuellen Chat anhalten" => {
            "Pause the running goal loop in the active chat"
        }
        "KI arbeitet autonom weiter, bis das genaue Ziel erreicht ist" => {
            "AI keeps working autonomously until the exact goal is achieved"
        }
        "Fortsetzen" => "Resume",
        "Max. Runden" => "Max rounds",
        "Prüfbefehl (optional)" => "Verify command (optional)",
        _ => key,
    }
}
