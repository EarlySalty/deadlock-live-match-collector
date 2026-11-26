Der Deadlock Live Match Collector für Windows x64 ist für die Live-Anzeige im Twitch-Overlay der Deutschen Deadlock Community vorgesehen. Dies sind die Hinweise für den geplanten ersten öffentlichen Release, nicht für ein Update einer bereits veröffentlichten Version.

Der vorgesehene API-v3-Vertrag (Upload-Schema 2) überträgt nur deinen Helden, die beobachtete Spielzeit und optional Pause sowie direkt vom Spiel gemeldete Mid-Boss-Daten. Zufällige Sitzungskennung und Ordnungszähler schützen vor alten Uploads. Die tatsächliche Match-ID und Drittspieler-Details werden nicht übertragen. Die Anzeige ist über deinen Twitch-Kanalnamen öffentlich abrufbar und nicht anonym. Nach einem Neustart muss der Kanalschlüssel erneuert werden. Eine lange unveränderte Pause kann aus der Anzeige verschwinden; ein Wechsel des Pausenstatus allein verlängert die Anzeige nicht.

Der Collector liest den Spielprozessspeicher, ohne das Spiel zu verändern. Read-only-Zugriff ist keine Garantie für die Zulässigkeit nach Valve-, Anti-Cheat- oder Turnierregeln. Die konkrete Nutzung muss vorab geprüft und freigegeben sein.

Nach Freigabe: Lade die ZIP für Windows x64 herunter und vergleiche ihre SHA-256-Prüfsumme mit `SHA256SUMS` aus demselben Release. `clamav-report.txt` dokumentiert den Scan der enthaltenen EXE samt Prüfsumme und Virensignaturstand. Die GitHub-Build-Attestierung lässt sich wie in der [README](https://github.com/EarlySalty/deadlock-live-match-collector#verify-a-download) beschrieben prüfen.

Windows SmartScreen kann beim ersten Start vor einer unbekannten App warnen. Der Collector hat keine Windows-Codesignatur. Nennt dein Virenscanner eine konkrete Bedrohung, lass die Datei gesperrt und melde den Fund mit Versions- und EXE-Prüfsumme im [Issue-Tracker](https://github.com/EarlySalty/deadlock-live-match-collector/issues), niemals mit deinem Kanalschlüssel.

Die Veröffentlichung setzt den nachgewiesenen Backend-Vertrag, Windows- und Regelprüfung, Datenschutzfreigabe, Rechteprüfung und technische Abnahme voraus.
