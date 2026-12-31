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
        "Aussehen" => "Appearance",
        "Aussehen anpassen" => "Customize Appearance",
        "Aussehen zurückgesetzt." => "Appearance reset to defaults.",
        "Farbschema, Paletten, Akzentfarbe, Typografie, Layout und Animationen." => {
            "Color scheme, palettes, accent color, typography, layout and animations."
        }
        "Farbschema, Paletten, Akzentfarbe, Schriftarten, Dichte und Zoom" => {
            "Color scheme, palettes, accent color, fonts, density and zoom"
        }
        "Allgemein, Aussehen, Anbieter, Terminal, Remote, Nutzung, Updates" => {
            "General, Appearance, Providers, Terminal, Remote, Usage, Updates"
        }
        "Sprache, Leistung, Workspace und Tastenkürzel." => {
            "Language, performance, workspace and keyboard shortcuts."
        }
        "Sprache & Region" => "Language & Region",
        "Live-Vorschau" => "Live Preview",
        "Zeige mir den aktuellen Build-Status." => "Show me the current build status.",
        "Alle Prüfungen grün:" => "All checks passed:",
        "Farbschema & Palette" => "Color Scheme & Palette",
        "Wähle Hell, Dunkel oder System sowie eine abgestimmte Oberflächen-Palette." => {
            "Choose Light, Dark or System along with a curated surface palette."
        }
        "Modus" => "Mode",
        "Farbpalette" => "Color Palette",
        "Mitternacht" => "Midnight",
        "Salbei" => "Sage",
        "Für aktive Elemente, Hervorhebungen, Fortschrittsbalken und Links." => {
            "Used for active states, highlights, progress bars and links."
        }
        "Eigener Hex-Farbwert" => "Custom Hex Color",
        "Format: #RRGGBB" => "Format: #RRGGBB",
        "Typografie & Skalierung" => "Typography & Scale",
        "Oberflächen-Zoom (Strg++ / − / 0), Chat-Textgröße sowie UI- und Code-Schriftarten." => {
            "Interface zoom (Ctrl++ / − / 0), chat text size, and UI & code fonts."
        }
        "Oberflächen-Zoom" => "Interface Zoom",
        "Chat-Schriftgröße" => "Chat Font Size",
        "Oberflächen-Schriftart" => "Interface Font",
        "Code-Schriftart" => "Code Font",
        "Oberfläche & Chat-Layout" => "Surface & Chat Layout",
        "Rundungen, Abstände, Lesebreite und Darstellung der Chat-Nachrichten." => {
            "Corner radius, spacing density, reading width and message presentation."
        }
        "Ecken-Stil" => "Corner Style",
        "Kantig" => "Sharp",
        "Weich" => "Rounded",
        "Abstände & Dichte" => "Spacing & Density",
        "Kompakt" => "Compact",
        "Großzügig" => "Spacious",
        "Chat-Breite" => "Chat Width",
        "Schmal" => "Narrow",
        "Breit" => "Wide",
        "Voll" => "Full",
        "Akzentfarbe für eigene Nachrichten" => "Accent tint for your messages",
        "Hebt eigene Chat-Nachrichten dezent in der gewählten Akzentfarbe hervor." => {
            "Subtly tints your own chat messages with the selected accent color."
        }
        "Zeitstempel anzeigen" => "Show timestamps",
        "Zeigt Uhrzeiten an Nachrichten im Chatverlauf an." => {
            "Displays message timestamps in the conversation."
        }
        "Bewegung & Scrollen" => "Motion & Scrolling",
        "Sanftes Scrollen (Smooth Scroll)" => "Smooth Scrolling",
        "Weiche, VSync-gekoppelte Scroll-Bewegung für das Mausrad." => {
            "Fluid VSync-synced wheel scrolling across scrollable areas."
        }
        "Animationen reduzieren" => "Reduce Motion",
        "Verzichtet auf Übergangs- und Einblende-Animationen für eine ruhigere Oberfläche." => {
            "Disables transition and entrance animations for a calmer interface."
        }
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
        "Hintergrundaufgaben" => "Background tasks",
        "Hintergrundaufgabe" => "Background task",
        "Aufgaben" => "Tasks",
        "Im Panel" => "In panel",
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
        "Nach unten" => "Move down",
        "Nach unten verschieben" => "Move down",
        "Zum Ende scrollen" => "Scroll to bottom",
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
        "3D Studio öffnen" => "Open 3D Studio",
        "3D-Modell öffnen" => "Open 3D Model",
        "3D-Modelle erstellen und anpassen" => "Create and refine 3D models",
        "3D-Modelle generieren und inspizieren" => "Generate and inspect 3D models",
        "ACP-Agenten (Agent Client Protocol)" => "ACP Agents (Agent Client Protocol)",
        "ACP-Vorlagen" => "ACP Presets",
        "API-Verbindungen (OpenAI-kompatibel)" => "API Connections (OpenAI-compatible)",
        "Agent hinzufügen" => "Add Agent",
        "Agenten & Swarm im Dock öffnen" => "Open Agents & Swarm in Dock",
        "Aktion" => "Action",
        "Ansicht & Sortierung" => "View & Sorting",
        "Antwort stoppen" => "Stop Response",
        "Arbeitsbaum und Diff im Seitenpanel anzeigen" => "Show working tree and diff in dock",
        "Arbeitsordner wechseln" => "Switch working folder",
        "Arbeitsordner wählen" => "Choose working folder",
        "Automatisch kompaktiert" => "Auto-compacted",
        "Automatisierte LLM-Pipelines verwalten" => "Manage automated LLM pipelines",
        "BERECHTIGUNGEN" => "PERMISSIONS",
        "Bilder erzeugen und bearbeiten" => "Generate and edit images",
        "Bildmodell wählen" => "Select image model",
        "CLI-Befehle direkt ausführen" => "Run CLI commands directly",
        "CLI-Werkzeuge öffnen" => "Open CLI Tools",
        "Chat" => "Chat",
        "Chat als Markdown kopieren" => "Copy chat as Markdown",
        "Chat- & CLI-Optionen" => "Chat & CLI Options",
        "Chat-Liste ein- oder ausblenden" => "Show or hide chat sidebar",
        "Chat-Ordner öffnen" => "Open chat folder",
        "DENKTIEFE" => "EFFORT",
        "Dateien oder Bilder anhängen" => "Attach files or images",
        "Dieser Chat" => "This Chat",
        "Direkt" => "Direct",
        "Direkt senden" => "Send directly",
        "Dock: Agenten & Swarm" => "Dock: Agents & Swarm",
        "Dock: Dateien" => "Dock: Files",
        "Dock: Git-Änderungen" => "Dock: Git Changes",
        "Einblenden" => "Show",
        "Einstellungen öffnen" => "Open Settings",
        "Erweiterte CLI-Optionen" => "Advanced CLI Options",
        "FALLBACK-REIHENFOLGE BEI LIMIT-FEHLERN" => "FALLBACK ORDER ON LIMIT ERRORS",
        "Fallback & Nutzungslimit" => "Fallback & Usage Limit",
        "Fallback-Modelle & Nutzungslimit" => "Fallback Models & Usage Limit",
        "Farbschema wechseln" => "Toggle Color Scheme",
        "Fragen, schreiben und besprechen" => "Ask, write and discuss",
        "Hinzufügen" => "Add",
        "Im Ordner zeigen" => "Reveal in Folder",
        "In Ordner verschieben" => "Move to folder",
        "In Warteschlange" => "In queue",
        "In Warteschlange einreihen" => "Add to queue",
        "In eigenem Fenster öffnen" => "Open in separate window",
        "Installiert Update …" => "Installing update …",
        "Integriertes PTY-Terminal ein- oder ausblenden" => "Show or hide integrated PTY terminal",
        "Isolierte Sandbox" => "Isolated Sandbox",
        "Jetzt senden" => "Send now",
        "Kanal wählen und nach neuen Releases suchen" => "Pick channel and check for new releases",
        "Keine Einträge geladen." => "No entries loaded.",
        "Keine Modelle gefunden" => "No models found",
        "Keine aktiven Anbieter verfügbar." => "No active providers available.",
        "Keine passenden Befehle oder Chats." => "No matching commands or chats.",
        "Keine passenden Chats gefunden." => "No matching chats found.",
        "Klicken zum Umbenennen" => "Click to rename",
        "Kontext kompaktieren" => "Compact context",
        "Kontingent-Schwelle aktivieren" => "Enable quota threshold",
        "Laufende Chat-Prozesse" => "Running Chat Processes",
        "Lokale Modelle & llama.cpp Runtime" => "Local Models & llama.cpp Runtime",
        "Lokale Modelle öffnen" => "Open Local Models",
        "Lokale Server suchen" => "Discover Local Servers",
        "MODELL HINZUFÜGEN" => "ADD MODEL",
        "Mit Dateien und Werkzeugen am Projekt arbeiten" => "Work on project with files and tools",
        "Mit entferntem Host verbinden oder Host verwalten" => {
            "Connect to remote host or manage this host"
        }
        "Modell wechseln" => "Switch Model",
        "Modell-Auswahl für den aktiven Chat öffnen" => "Open model picker for the active chat",
        "Modellkatalog & eigene Modelle" => "Model Catalog & Custom Models",
        "Neue Unterhaltung im aktuellen Tab starten" => "Start a new conversation in current tab",
        "Neuen Chat in eigenem Tab öffnen" => "Open new chat in a separate tab",
        "Noch keine Chats vorhanden." => "No chats yet.",
        "Nutzung & Limits öffnen" => "Open Usage & Limits",
        "Ollama-Verwaltung" => "Ollama Management",
        "Ordner wählen" => "Choose Folder",
        "PROAKTIVES NUTZUNGSLIMIT FÜR DIESEN CHAT" => "PROACTIVE USAGE LIMIT FOR THIS CHAT",
        "Pfad" => "Path",
        "Projekt ausblenden" => "Hide project",
        "Projektdateien im Seitenpanel öffnen" => "Open project files in dock",
        "Projektordner hinzufügen" => "Add project folder",
        "Projektordner verschieben" => "Move project folder",
        "Python-Runtime & HuggingFace-Modelle" => "Python Runtime & Hugging Face Models",
        "Quorum Remote öffnen" => "Open Quorum Remote",
        "Seitenleiste umschalten" => "Toggle Sidebar",
        "Seitenpanels (Dateien, Agenten, Git)" => "Side panels (Files, Agents, Git)",
        "Speichern unter" => "Save As",
        "Standard (Alle Chats)" => "Default (All Chats)",
        "Standard übernehmen" => "Use default",
        "Stopp" => "Stop",
        "Suche / importiere CLI-Sitzungen …" => "Search / import CLI sessions …",
        "System-Zusammenfassung" => "System Summary",
        "Token-Statistiken und Kontingent-Limits" => "Token statistics and quota limits",
        "Updates prüfen" => "Check for Updates",
        "Verbindung hinzufügen" => "Add Connection",
        "Verlauf kompaktiert" => "History compacted",
        "Verlauf wird kompaktiert …" => "Compacting history …",
        "Vorlagen (Presets)" => "Presets",
        "Wiederherstellen" => "Restore",
        "Workflows öffnen" => "Open Workflows",
        "ZUSÄTZLICHE ORDNER" => "ADDITIONAL FOLDERS",
        "Zeitfenster" => "Window",
        "Beliebig" => "Any",
        "Kurzzeit (5h)" => "Short (5h)",
        "Woche / Monat" => "Weekly / Monthly",
        "Fallback nutzen" => "Use fallback",
        "Anhalten" => "Stop",
        "Aktiv für dieses Modell" => "Active for this model",
        "Fenster abgelaufen" => "Window expired",
        "Weitere Kontingente" => "Other Quotas",
        "Zu Dunkel wechseln" => "Switch to Dark",
        "Zu Hell wechseln" => "Switch to Light",
        "Ältere Chat-Nachrichten zusammenfassen" => "Summarize older chat messages",
        "Übergabe" => "Handoff",
        "Suchen …" => "Search …",
        "Befehl oder Chat suchen …" => "Search command or chat …",
        "Im Chat suchen …" => "Search in chat …",
        "Sitzungen suchen …" => "Search sessions …",
        "3D-Modell beschreiben oder anpassen …" => "Describe or refine 3D model …",
        "Remote-Nachricht schreiben …" => "Write remote message …",
        "Remote-Chats suchen …" => "Search remote chats …",
        "Eingabetext für Workflow-Start …" => "Input text for workflow start …",
        "Bild beschreiben …" => "Describe image …",
        "3D-Modell beschreiben …" => "Describe 3D model …",
        "Alle Änderungen" => "All changes",
        "Kein Ordner gewählt." => "No folder selected.",
        "Kein Git-Repository." => "Not a Git repository.",
        "Gekoppelt" => "Paired",
        "Alle stoppen" => "Stop all",
        "Werkzeuge" => "Tools",
        "Öffnen" => "Open",
        "Pfad kopiert." => "Path copied.",
        "Öffnen / Export" => "Open / Export",
        "Live beenden" => "Stop Live",
        "Projektordner öffnen" => "Open project folder",
        "Auswahl laden" => "Download selected",
        "Datei importieren" => "Import file",
        "Ordner importieren" => "Import folder",
        "Umgebung aktualisieren" => "Update environment",
        "Laden" => "Load",
        "Entladen" => "Unload",
        "Geladen" => "Loaded",
        "Pause" => "Pause",
        "Abspielen" => "Play",
        "Quorum öffnen" => "Open Quorum",
        "Quorum anzeigen" => "Show Quorum",
        "In den Tray ausblenden" => "Hide to tray",
        "Beenden" => "Quit",
        "Quorum beenden" => "Quit Quorum",
        "Fenster schließen und Quorum im Hintergrund weiterführen" => {
            "Close the window and keep Quorum running in the background"
        }
        "Fenster, Tray-Symbol und Hintergrunddienst beenden" => {
            "Close window, tray icon and background service"
        }
        "System-Tray ist aktuell nicht aktiv." => "System tray is currently not active.",
        "System-Tray & Hintergrundbetrieb" => "System Tray & Background Mode",
        "Mit `quorum --tray` startet Quorum direkt versteckt im System-Tray." => {
            "Launch with `quorum --tray` to start hidden directly in the system tray."
        }
        "Im System-Tray anzeigen" => "Show in system tray",
        "Zeigt das Quorum-Symbol in der Systemleiste zum schnellen Öffnen und Beenden." => {
            "Displays the Quorum icon in the system tray for quick access and quitting."
        }
        "Beim Schließen im Tray weiterlaufen" => "Keep running in tray on close",
        "Fenster schließen blendet Quorum in den Tray aus; Strg+Q oder das Tray-Menü beendet die App vollständig." => {
            "Closing the window hides Quorum to the tray; use Ctrl+Q or the tray menu to quit."
        }
        "Kein System-Tray-Host erkannt (z. B. GNOME ohne AppIndicator). Beim Schließen wird Quorum daher regulär beendet." => {
            "No system tray host detected (e.g. GNOME without AppIndicator). Closing the window will quit Quorum normally."
        }
        "Quorum vollständig beenden" => "Quit Quorum completely",
        "Diskussion" => "Discuss",
        "KI-Diskussion" => "AI Discussion",
        "KI-Diskussionsrunde" => "AI Roundtable Discussion",
        "KI-Diskussion öffnen" => "Open AI Discussion",
        "Mehrere KI-Modelle über ein Thema diskutieren & Markdown erstellen lassen" => {
            "Let multiple AI models debate a topic and author a rich Markdown report"
        }
        "Lass mehrere KI-Modelle über dein Thema debattieren, sich einigen und ein strukturiertes Markdown-Ergebnis erstellen." => {
            "Let multiple AI models debate your topic, reach consensus, and produce a structured Markdown report."
        }
        "Neue Diskussion" => "New Discussion",
        "DISKUSSIONEN" => "DISCUSSIONS",
        "Noch keine Diskussionen." => "No discussions yet.",
        "Diskussionsthema" => "Discussion Topic",
        "Beispiele:" => "Examples:",
        "TEILNEHMENDE KI-MODELLE" => "PARTICIPATING AI MODELS",
        "Modell hinzufügen" => "Add model",
        "Modell zur Diskussion hinzufügen" => "Add model to discussion",
        "Teilnehmer-Modell wählen" => "Choose participant model",
        "Keine Modelle für diesen Anbieter gefunden." => "No models found for this provider.",
        "Rolle wählen" => "Choose role",
        "Rolle / Perspektive" => "Role / Perspective",
        "Dieses Modell schreibt das finale Markdown-Dokument" => {
            "This model writes the final Markdown document"
        }
        "Autor" => "Author",
        "DAUER & DISKUSSIONSSTIL" => "DURATION & DISCUSSION STYLE",
        "Minuten:" => "Minutes:",
        "Max. Runden:" => "Max rounds:",
        "Bei Einigung direkt Markdown erstellen" => "Synthesize Markdown immediately on consensus",
        "Projektkontext (nur lesen)" => "Project context (read-only)",
        "Diskussion starten" => "Start discussion",
        "Ansicht" => "Report",
        "Quelltext" => "Source",
        "Runde" => "Round",
        "Runden" => "Rounds",
        "Beiträge" => "Turns",
        "Konsens" => "Consensus",
        "Konsens-Fortschritt" => "Consensus progress",
        "Zeitbudget" => "Time budget",
        "THEMA DER DISKUSSION" => "DISCUSSION TOPIC",
        "Argumentiert …" => "Arguing …",
        "Formuliert Beitrag …" => "Drafting response …",
        "Einwerfen" => "Interject",
        "In Gruppe diskutieren" => "Discuss with group",
        "Pausieren" => "Pause",
        "Weiterdiskutieren" => "Continue discussion",
        "Jetzt zusammenfassen" => "Synthesize now",
        "Zusammenfassen" => "Synthesize",
        "Markdown kopieren" => "Copy Markdown",
        "Als .md exportieren" => "Export .md",
        "Im Chat nutzen" => "Use in Chat",
        "Lesemodus beenden" => "Exit focus reader",
        "Fokus-Lesemodus" => "Focus reader mode",
        "Gliederung & Statistik ein-/ausblenden" => "Toggle outline & stats",
        "Erstelle strukturiertes Markdown-Ergebnis …" => {
            "Generating structured Markdown report …"
        }
        "Synthese läuft" => "Synthesizing",
        "Gemeinsame Einigung erzielt" => "Consensus reached",
        "Diskussions-Ergebnis" => "Discussion Result",
        "INHALTSVERZEICHNIS" => "TABLE OF CONTENTS",
        "Keine Überschriften erkannt." => "No headings detected.",
        "DOKUMENT-ÜBERSICHT" => "DOCUMENT OVERVIEW",
        "Wörter" => "Words",
        "Lesezeit" => "Read time",
        "Abschnitte" => "Sections",
        "Callouts" => "Callouts",
        "Tabellen" => "Tables",
        "Code & Details" => "Code & Details",
        "Checkliste" => "Checklist",
        "MODELL-KONSENS" => "MODEL CONSENSUS",
        "Quellen & Fußnoten" => "Sources & Footnotes",
        "Hinweis" => "Note",
        "Tipp" => "Tip",
        "Wichtig" => "Important",
        "Warnung" => "Warning",
        "Risiko" => "Caution",
        "Fazit" => "Summary",
        "Pro" => "Pro",
        "Kontra" => "Con",
        "Übernehmen" => "Apply",
        "BILDGENERIERUNG (OPTIONAL)" => "IMAGE GENERATION (OPTIONAL)",
        "Bilder mit Modell-Meinung erstellen" => "Create images with model feedback",
        "Keine Bild-Engine gefunden. Installiere Codex, Antigravity oder ein Ollama-Bildmodell." => {
            "No image engine found. Install Codex, Antigravity, or an Ollama image model."
        }
        "Nach Zusammenfassung automatisch erstes Bild erzeugen (danach können Modelle bewerten & anpassen)" => {
            "Automatically generate initial image after synthesis (models can critique & refine afterwards)"
        }
        "Bild erstellen" => "Generate image",
        "Bild anpassen" => "Refine image",
        "Neues Bild" => "New image",
        "Bild wird erstellt …" => "Generating image …",
        "Modell-Meinungen und Anpassungen werden in einen Bild-Prompt umgesetzt." => {
            "Translating model opinions and adjustments into an image prompt."
        }
        "Meinungen einholen" => "Get model opinions",
        "Nach Meinungen anpassen" => "Refine from opinions",
        "Prompt" => "Prompt",
        "Sicherheit & Docker" => "Security & Docker",
        "Sicherheit, Docker & Experimental" => "Security, Docker & Experimental",
        "Sicherheit, Docker & CodeArt" => "Security, Docker & CodeArt",
        "KI-Agenten dockerizen, Zugriffsrechte in 4 Modi einschränken und experimentelle CodeArt-Tools aktivieren." => {
            "Dockerize AI agents, restrict permissions across 4 access modes, and enable experimental CodeArt self-coded tools."
        }
        "KI-Agenten dockerizen, 4 Zugriffsmodi und Experimental CodeArt konfigurieren" => {
            "Configure AI agent Dockerization, 4 access modes, and Experimental CodeArt"
        }
        "Zugriffsrechte-Modus (4 Modi)" => "Access Control Mode (4 Modes)",
        "Standard-Sicherheitsstufe für alle KI-Agenten (kann pro Chat in den Chat-Optionen überschrieben werden)." => {
            "Default security level for all AI agents (can be overridden per chat in Chat Options)."
        }
        "KI-Agenten Dockerizen" => "Dockerize AI Agents",
        "Führt CLI-Agenten und CodeArt-Tools isoliert in Docker-Containern aus (mit no-new-privileges, --cap-drop=ALL und Non-Root-User)." => {
            "Runs CLI agents and CodeArt tools inside isolated Docker containers (with no-new-privileges, --cap-drop=ALL, and non-root user)."
        }
        "Alle CLI-Agenten standardmäßig dockerizen" => "Dockerize all CLI agents by default",
        "In den Modi „Nur Docker-Container“ und „Container + PC-Infos“ ist Docker automatisch aktiv." => {
            "Docker is automatically enforced in Container Only and Container + Host Info modes."
        }
        "Experimental: CodeArt (Selbst-gecodete Tools)" => {
            "Experimental: CodeArt (Self-Coded Tools)"
        }
        "Ersetzt vordefinierte Tools und MCP-Server: die KI programmiert ihre Werkzeuge in Code (Node.js, TypeScript, Python, Shell) selbst und führt sie im gewählten Sicherheits-/Docker-Modus aus." => {
            "Replaces fixed tools and MCP servers: the AI codes its own tools (Node.js, TypeScript, Python, Shell) and runs them inside the selected security/Docker mode."
        }
        "CodeArt statt Tools & MCP verwenden" => "Use CodeArt instead of Tools & MCP",
        "Funktioniert mit allen Anbietern (auch API, Ollama und lokalen Modellen). Wiederverwendbare Tools landen in .quorum/codeart-tools/." => {
            "Works with all providers (including API, Ollama, and local models). Reusable tools are stored in .quorum/codeart-tools/."
        }
        "Max. automatische CodeArt-Runden" => "Max automatic CodeArt rounds",
        "Unbegrenzt (läuft bis zur finalen Antwort oder Abbruch)" => {
            "Unlimited (runs until final answer or cancellation)"
        }
        "Remote-Verbindung trennen" => "Disconnect remote connection",
        "Ohne Ordner" => "No folder",
        "Duplizieren" => "Duplicate",
        "Im Docker-Container (durch Modus erzwungen)" => "In Docker container (enforced by mode)",
        "Im Docker-Container ausführen (Dockerize)" => "Run in Docker container (Dockerize)",
        "Experimental: CodeArt (eigene Tools statt MCP)" => {
            "Experimental: CodeArt (self-coded tools instead of MCP)"
        }
        _ => key,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_move_down_and_scroll_to_bottom() {
        assert_eq!(tr(Lang::En, "Nach unten"), "Move down");
        assert_eq!(tr(Lang::En, "Nach unten verschieben"), "Move down");
        assert_eq!(tr(Lang::En, "Zum Ende scrollen"), "Scroll to bottom");
        assert_eq!(tr(Lang::De, "Nach unten"), "Nach unten");
    }
}
