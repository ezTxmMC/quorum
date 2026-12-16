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
        _ => key,
    }
}
