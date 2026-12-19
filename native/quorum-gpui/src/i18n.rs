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
        "Nächste Nachricht als Ziel" => "Start next message as goal",
        "Ausblenden" => "Dismiss",
        "Aus Warteschlange entfernen" => "Remove from queue",
        "Workflow löschen" => "Delete workflow",
        "Noch keine Workflows angelegt." => "No workflows created yet.",
        "Erstelle einen neuen Workflow oder wähle links einen aus." => {
            "Create a new workflow or select one on the left."
        }
        "Ungespeichert" => "Unsaved",
        "Läuft …" => "Running …",
        "Bereit" => "Ready",
        "Nicht eingerichtet" => "Not configured",
        "Einrichten" => "Set up",
        "Suchen" => "Search",
        "Sucht …" => "Searching …",
        "Installiert" => "Installed",
        "Fehlt" => "Missing",
        "Neu erkennen" => "Re-detect",
        "Prüft …" => "Checking …",
        "Android-App laden" => "Download Android App",
        "Lokale KI-Modelle & Python-Laufzeit verwalten" => {
            "Manage local AI models & Python runtime"
        }
        "Provider-CLIs prüfen, erkennen und direkt ausführen" => {
            "Inspect, detect and run provider CLIs directly"
        }
        "Lokale KI-Laufzeit (Python · llama.cpp · Diffusers)" => {
            "Local AI Runtime (Python · llama.cpp · Diffusers)"
        }
        "Hugging Face durchsuchen" => "Search Hugging Face",
        "Keine passenden Modelle auf Hugging Face gefunden." => {
            "No matching models found on Hugging Face."
        }
        "Warteschlange" => "Queue",
        "Aktives Ziel" => "Active Goal",
        "Arbeitsverzeichnis ist sauber." => "Working directory is clean.",
        "BERECHTIGUNGEN FÜR DIESEN CHAT" => "PERMISSIONS FOR THIS CHAT",
        "NEUES TERMINAL MIT …" => "NEW TERMINAL WITH …",
        "Chats werden geladen …" => "Loading chats …",
        "Chatverlauf wird geladen …" => "Loading chat history …",
        "Globaler System-Prompt" => "Global System Prompt",
        "Anbieter-System-Prompt" => "Provider System Prompt",
        "Anbieter-Einstellungen" => "Provider settings",
        "Angepasst" => "Customized",
        "Zurücksetzen" => "Reset",
        "Standard-Modell" => "Default Model",
        "Standard-Chat-Modus" => "Default Chat Mode",
        "Standard-Berechtigungsmodus" => "Default Permission Mode",
        "Standard-Denktiefe" => "Default Effort",
        "Geschwindigkeit" => "Speed",
        "Automatisch" => "Automatic",
        "Aktiv" => "Active",
        "Zusätzliche CLI-Argumente" => "Extra CLI Arguments",
        "Benutzerdefinierter Binary-Pfad" => "Custom Binary Path",
        "Ollama Host-URL" => "Ollama Host URL",
        "Reihenfolge festlegen, Anbieter aktivieren und individuelle Standards konfigurieren." => {
            "Order providers, toggle availability and configure per-provider defaults."
        }
        "Wird automatisch allen Chats und Anbietern vorangestellt (Global → Anbieter → Chat)." => {
            "Automatically prepended to all chats and providers (Global → Provider → Chat)."
        }
        "Wird nach dem globalen System-Prompt für alle Chats dieses Anbieters angewendet." => {
            "Applied after the global system prompt for all chats using this provider."
        }
        "Standardverhalten, globaler System-Prompt, Modellauswahl und Import." => {
            "Default behavior, global system prompt, model picker and import."
        }
        "Anpassen" => "Edit",
        "Aufklappen" => "Expand",
        "Einklappen" => "Collapse",
        "Vorheriger Treffer" => "Previous match",
        "Nächster Treffer" => "Next match",
        "Im Chat suchen" => "Search in chat",
        "Geschlossenen Tab wiederherstellen" => "Reopen closed tab",
        "Letzte Antwort kopieren" => "Copy last reply",
        "Aktiven Chat duplizieren / forken" => "Duplicate / fork active chat",
        "Aktiven Chat umbenennen" => "Rename active chat",
        "Zuletzt geschlossenen Chat-Tab erneut öffnen" => {
            "Reopen the most recently closed chat tab"
        }
        "Nachrichten, Gedanken und Tool-Ausgaben durchsuchen" => {
            "Search messages, reasoning and tool outputs"
        }
        "Neueste KI-Antwort als Markdown kopieren" => "Copy the latest AI response as Markdown",
        "Unabhängige Kopie des Verlaufs in neuem Tab öffnen" => {
            "Open an independent copy of this conversation in a new tab"
        }
        "Titel direkt in der Seitenleiste bearbeiten" => {
            "Edit the chat title inline in the sidebar"
        }
        "Chat-Einstellungen und globalen System-Prompt öffnen" => {
            "Open Chat settings and global system prompt"
        }
        "Standardmodelle, Prompts und Modi je Anbieter anpassen" => {
            "Configure default models, prompts and modes per provider"
        }
        _ => key,
    }
}
