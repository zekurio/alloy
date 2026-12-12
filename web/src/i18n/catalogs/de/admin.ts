import type { TranslationCatalog } from "../catalog"

export const ADMIN_MESSAGES = {
  "A Hugging Face repository, owner/name with an optional @revision, that the classifier downloads on first use. A name without a slash is a model placed on the classifier's disk by hand.":
    "Ein Hugging-Face-Repository, owner/name mit optionaler @revision, das der Klassifikator bei der ersten Verwendung herunterlädt. Ein Name ohne Schrägstrich ist ein Modell, das von Hand auf dem Datenträger des Klassifikators abgelegt wurde.",
  "Add hashtag": "Hashtag hinzufügen",
  "Add the classifier URL above to start suggesting games.":
    "Trage oben die Klassifikator-URL ein, um Spiele vorzuschlagen.",
  "Add tier": "Stufe hinzufügen",
  "Add webhook": "Webhook hinzufügen",
  Admin: "Admin",
  Administration: "Administration",
  Advanced: "Erweitert",
  "Alloy default": "Alloy-Standard",
  "alloy-ml {version}": "alloy-ml {version}",
  "Announce published clips to Discord or your own endpoint.":
    "Kündige veröffentlichte Clips auf Discord oder deinem eigenen Endpunkt an.",
  "Apple VideoToolbox": "Apple VideoToolbox",
  "Applies to accounts created from now on and to upload links issued after saving.":
    "Gilt für ab jetzt erstellte Konten und für Upload-Links, die nach dem Speichern ausgestellt werden.",
  "Applies to uploaded avatars and avatars synced from sign-in providers.":
    "Gilt für hochgeladene Avatare und mit Anmeldeanbietern synchronisierte Avatare.",
  Audio: "Audio",
  "Audio bitrate": "Audio-Bitrate",
  Authentication: "Authentifizierung",
  "Authorization URL": "Autorisierungs-URL",
  "Avatar claim": "Avatar-Claim",
  "Avatar size (MiB)": "Avatar-Größe (MiB)",
  Ban: "Sperren",
  "Ban user": "Nutzer sperren",
  "Ban {username}?": "{username} sperren?",
  Banned: "Gesperrt",
  Branding: "Branding",
  "Callback URL": "Callback-URL",
  "Changes apply immediately to new uploads, screenshot edits, and queued screenshots when processing starts.":
    "Änderungen gelten sofort für neue Uploads, Screenshot-Bearbeitungen und wartende Screenshots, sobald deren Verarbeitung beginnt.",
  "Changes apply to new uploads. Existing clips re-encode in the background and keep playing their current renditions until replacements are ready.":
    "Änderungen gelten für neue Uploads. Vorhandene Clips werden im Hintergrund neu codiert und spielen ihre aktuellen Renditionen weiter ab, bis die neuen bereit sind.",
  "Check again": "Erneut prüfen",
  "Check the URL and that alloy-ml is running. Uploads work without suggestions meanwhile.":
    "Prüfe die URL und ob alloy-ml läuft. Uploads funktionieren solange ohne Vorschläge.",
  Checked: "Geprüft",
  "Checking the classifier…": "Klassifikator wird geprüft…",
  "Checking...": "Wird geprüft...",
  Classifier: "Klassifikator",
  "Classifier URL": "Klassifikator-URL",
  "Client ID": "Client-ID",
  "Client secret": "Client-Secret",
  "Client secret basic": "Client Secret Basic",
  "Client secret post": "Client Secret Post",
  "Clip announcement queued": "Clip-Ankündigung eingereiht",
  Codec: "Codec",
  "Codec & encoding": "Codec & Kodierung",
  "Colors buttons, links, and highlights in the Alloy theme for everyone on this server.":
    "Färbt Schaltflächen, Links und Hervorhebungen im Alloy-Theme für alle auf diesem Server.",
  "Copy callback URL": "Callback-URL kopieren",
  "Couldn't check the classifier": "Klassifikator konnte nicht geprüft werden",
  "Couldn't copy callback URL": "Callback-URL konnte nicht kopiert werden",
  "Couldn't create the link": "Link konnte nicht erstellt werden",
  "Couldn't create webhook": "Webhook konnte nicht erstellt werden",
  "Couldn't delete webhook": "Webhook konnte nicht gelöscht werden",
  "Couldn't detect encoders": "Encoder konnten nicht erkannt werden",
  "Couldn't load SteamGridDB artwork":
    "SteamGridDB-Bilder konnten nicht geladen werden",
  "Couldn't load accounts": "Konten konnten nicht geladen werden",
  "Couldn't load more users": "Weitere Nutzer konnten nicht geladen werden",
  "Couldn't load webhooks": "Webhooks konnten nicht geladen werden",
  "Couldn't load {model}": "{model} konnte nicht geladen werden",
  "Couldn't reach the classifier": "Klassifikator nicht erreichbar",
  "Couldn't reannounce clip": "Clip konnte nicht erneut angekündigt werden",
  "Couldn't remove from queue":
    "Eintrag konnte nicht aus der Warteschlange entfernt werden",
  "Couldn't remove user": "Nutzer konnte nicht entfernt werden",
  "Couldn't save webhook": "Webhook konnte nicht gespeichert werden",
  "Couldn't send test": "Test konnte nicht gesendet werden",
  "Couldn't update authentication":
    "Authentifizierung konnte nicht aktualisiert werden",
  "Couldn't update backdrop": "Hintergrund konnte nicht aktualisiert werden",
  "Couldn't update user": "Nutzer konnte nicht aktualisiert werden",
  "Couldn't update webhook": "Webhook konnte nicht aktualisiert werden",
  "Couldn't verify the setup token": "Setup-Token konnte nicht geprüft werden",
  "Create a link that lets one person make an account here with a username and a passkey.":
    "Erstelle einen Link, mit dem eine Person hier ein Konto mit Nutzername und Passkey anlegen kann.",
  "Create a passkey link for {username}?":
    "Passkey-Link für {username} erstellen?",
  "Create accounts": "Konten erstellen",
  "Create link": "Link erstellen",
  "Create passkey link": "Passkey-Link erstellen",
  "Create the admin account": "Admin-Konto erstellen",
  "Customizations stop automatic SteamGridDB updates for this game.":
    "Anpassungen stoppen automatische SteamGridDB-Aktualisierungen für dieses Spiel.",
  "Default ({codec})": "Standard ({codec})",
  "Default codec for every rendition. Individual tiers in the ladder can override it.":
    "Standard-Codec für jede Qualitätsstufe. Einzelne Stufen der Leiter können ihn überschreiben.",
  "Default storage quota (GiB)": "Standard-Speicherkontingent (GiB)",
  "Delete this game?": "Dieses Spiel löschen?",
  "Delete this webhook?": "Diesen Webhook löschen?",
  "Delete user": "Nutzer löschen",
  "Delete webhook": "Webhook löschen",
  "Delete {username}?": "{username} löschen?",
  "Delivered {time}": "Zugestellt {time}",
  "Demote yourself from the profile page after promoting another admin first.":
    "Stuf dich selbst auf der Profilseite herab, nachdem du zuerst einen anderen Admin befördert hast.",
  Detected: "Erkannt",
  "Detecting encoders...": "Encoder werden erkannt …",
  "Detecting...": "Wird erkannt …",
  "Disable Link": "Link deaktivieren",
  Discord: "Discord",
  "Display name": "Anzeigename",
  "Downloading {model}…": "{model} wird heruntergeladen…",
  "Edit game": "Spiel bearbeiten",
  "Edit user": "Nutzer bearbeiten",
  "Edit user accounts, roles, and moderation state.":
    "Bearbeite Nutzerkonten, Rollen und Moderationsstatus.",
  "Edit webhook": "Webhook bearbeiten",
  "Enable password-free sign-in and registration with passkeys.":
    "Aktiviere passwortlose Anmeldung und Registrierung mit Passkeys.",
  "Encoder used for GPU-accelerated encoding. Decoding and scaling always stay on the CPU.":
    "Encoder für GPU-beschleunigte Kodierung. Dekodierung und Skalierung laufen weiterhin auf der CPU.",
  Encoding: "Wird kodiert",
  "Encoding {tier} ({index}/{count})": "{tier} wird codiert ({index}/{count})",
  "Endpoint URL": "Endpunkt-URL",
  "Endpoints are only needed when the provider has no discovery document. Claims name the profile fields Alloy reads.":
    "Endpunkte braucht es nur, wenn der Anbieter kein Discovery-Dokument hat. Claims benennen die Profilfelder, die Alloy liest.",
  "Enter a full URL, such as http://127.0.0.1:3003.":
    "Gib eine vollständige URL ein, etwa http://127.0.0.1:3003.",
  "Enter a Hugging Face repository or a model name.":
    "Gib ein Hugging-Face-Repository oder einen Modellnamen ein.",
  "Enter a VA-API render node path.": "Gib einen VA-API-Render-Node-Pfad an.",
  "Enter a positive quota, or leave it empty, and an upload link lifetime from {min} to {max} minutes.":
    "Gib ein positives Kontingent ein oder lass es leer, und eine Gültigkeit für Upload-Links von {min} bis {max} Minuten.",
  "Enter positive limits up to {size} MiB or {pixels} megapixels.":
    "Gib positive Limits bis zu {size} MiB oder {pixels} Megapixeln ein.",
  "Enter the repository as owner/name, not its web address.":
    "Gib das Repository als owner/name ein, nicht seine Webadresse.",
  "Every public clip is announced once per webhook. Authors can opt out in their preferences.":
    "Jeder öffentliche Clip wird pro Webhook einmal angekündigt. Autoren können dies in ihren Einstellungen abwählen.",
  "Every upload is encoded into these renditions. Tiers above the source resolution are skipped, and the selected link preview tier powers social embeds.":
    "Jeder Upload wird in diese Qualitätsstufen kodiert. Stufen oberhalb der Quellauflösung werden übersprungen, und die ausgewählte Link-Vorschau-Stufe versorgt Social-Einbettungen.",
  FFmpeg: "FFmpeg",
  Fade: "Ausblendung",
  "Failed to load users": "Nutzer konnten nicht geladen werden",
  "Failed {time}": "Fehlgeschlagen {time}",
  "Fetch user info": "Nutzerinfos abrufen",
  "File size limits before resizing. These images also have a 24-megapixel decoding limit.":
    "Dateigrößenlimits vor der Größenanpassung. Für diese Bilder gilt außerdem ein Dekodierungslimit von 24 Megapixeln.",
  Fluxer: "Fluxer",
  "Game artwork size (MiB)": "Spielgrafik-Größe (MiB)",
  "Game suggestions": "Spielvorschläge",
  "Game suggestions are off. New uploads don't ask the classifier.":
    "Spielvorschläge sind aus. Neue Uploads fragen den Klassifikator nicht.",
  Generic: "Generisch",
  "Give people an account on their first sign-in. When off, only accounts that are already linked can sign in.":
    "Legt beim ersten Anmelden ein Konto an. Wenn aus, können sich nur bereits verknüpfte Konten anmelden.",
  "H.264 (AVC)": "H.264 (AVC)",
  "HEVC (H.265)": "HEVC (H.265)",
  "Hardware acceleration": "Hardware-Beschleunigung",
  Hashtags: "Hashtags",
  Height: "Höhe",
  "Height must be an even number from 144 to 4320.":
    "Die Höhe muss eine gerade Zahl von 144 bis 4320 sein.",
  "How Alloy sends the client secret to the token endpoint.":
    "Wie Alloy das Client-Secret an den Token-Endpunkt sendet.",
  "How long a clip upload has to finish before its upload link expires.":
    "Wie lange ein Clip-Upload Zeit hat, bevor sein Upload-Link abläuft.",
  "How much of your quota your clips are using.":
    "Wie viel deines Kontingents deine Clips belegen.",
  Icon: "Symbol",
  "Identifies the account at the provider. Changing it breaks existing links.":
    "Identifiziert das Konto beim Anbieter. Eine Änderung trennt bestehende Verknüpfungen.",
  "Intel Quick Sync": "Intel Quick Sync",
  "Invalid quota": "Ungültiges Kontingent",
  "Invalid registration request.": "Ungültige Registrierungsanfrage.",
  "Invite link": "Einladungslink",
  "Invite someone": "Jemanden einladen",
  "Issuer URL": "Aussteller-URL",
  "It stops receiving announcements. Clips it already received are not re-sent if you add it back.":
    "Er erhält keine Ankündigungen mehr. Bereits zugestellte Clips werden nicht erneut gesendet, wenn du ihn wieder hinzufügst.",
  "Jellyfin FFmpeg": "Jellyfin FFmpeg",
  "Keep between 1 and 6 rendition tiers.":
    "Behalte zwischen 1 und 6 Qualitätsstufen bei.",
  "Leave blank to keep the current URL.":
    "Leer lassen, um die aktuelle URL zu behalten.",
  "Leave blank to keep the current secret.":
    "Leer lassen, um das aktuelle Secret zu behalten.",
  "Leave the query and fragment out of the URL.":
    "Lass Query und Fragment aus der URL weg.",
  "Leave the user name and password out of the URL.":
    "Lass Benutzername und Passwort aus der URL weg.",
  "Let anyone create an account with a passkey. Single sign-on has its own Create accounts setting.":
    "Erlaube allen, ein Konto mit einem Passkey zu erstellen. Single Sign-on hat eine eigene Einstellung „Konten erstellen“.",
  "Link preview": "Link-Vorschau",
  "Loading quality...": "Qualität wird geladen...",
  Login: "Login",
  "Login backdrop": "Login-Hintergrund",
  "Login page preview": "Vorschau der Login-Seite",
  Logo: "Logo",
  "Manage usernames": "Nutzernamen verwalten",
  "Max FPS": "Max. FPS",
  "Max FPS must be from 1 to 240.": "Max. FPS muss zwischen 1 und 240 liegen.",
  "Max bitrate": "Max. Bitrate",
  "Max bitrate must be from 100 to 100000 kbps.":
    "Die max. Bitrate muss zwischen 100 und 100000 kbps liegen.",
  "Maximum size of an uploaded profile banner.":
    "Maximale Größe eines hochgeladenen Profilbanners.",
  "Maximum size of an uploaded screenshot and its stored PNG.":
    "Maximale Größe eines hochgeladenen Screenshots und der gespeicherten PNG-Datei.",
  "Maximum size of each uploaded game cover, hero, logo, or icon.":
    "Maximale Größe jedes hochgeladenen Spielcovers, Titelbilds, Logos oder Symbols.",
  "Maximum width × height, including rotated screenshot edits.":
    "Maximales Produkt aus Breite und Höhe, auch bei gedrehten Screenshots.",
  Model: "Modell",
  "NVIDIA NVENC": "NVIDIA NVENC",
  "Never used": "Nie verwendet",
  "New webhook": "Neuer Webhook",
  "No active jobs": "Keine aktiven Aufgaben",
  "No sign-in method is available. Turn on passkeys, or configure single sign-on with the ALLOY_OIDC_* variables, then reload this page.":
    "Keine Anmeldemethode verfügbar. Schalte Passkeys ein oder richte Single Sign-on mit den ALLOY_OIDC_*-Variablen ein und lade die Seite dann neu.",
  "No users yet": "Noch keine Nutzer",
  "No webhooks yet": "Noch keine Webhooks",
  "No {label} artwork on SteamGridDB.":
    "Keine Bilder für {label} auf SteamGridDB.",
  "Only games without clips can be deleted.":
    "Nur Spiele ohne Clips können gelöscht werden.",
  "Open registrations": "Offene Registrierungen",
  "Open registrations is off, but {provider} still creates accounts on first sign-in. Turn off Create accounts under Single sign-on to stop it.":
    "Offene Registrierungen sind aus, aber {provider} erstellt bei der ersten Anmeldung weiterhin Konten. Schalte „Konten erstellen“ unter Single Sign-on aus, um das zu beenden.",
  PKCE: "PKCE",
  "Passkey link for {username}": "Passkey-Link für {username}",
  "Profile banner size (MiB)": "Profilbanner-Größe (MiB)",
  "Profile images & artwork": "Profilbilder & Grafiken",
  "Profile picture URL, imported for accounts without an avatar.":
    "URL des Profilbilds, wird für Konten ohne Avatar übernommen.",
  Provider: "Anbieter",
  "Public clips are announced here as soon as they finish encoding.":
    "Öffentliche Clips werden hier angekündigt, sobald ihre Kodierung fertig ist.",
  Quality: "Qualität",
  "Queuing announcement…": "Ankündigung wird eingereiht…",
  "Quota claim": "Kontingent-Claim",
  "Quota must be blank or a positive GiB value within the safe integer range.":
    "Das Kontingent muss leer oder ein positiver GiB-Wert im sicheren Ganzzahlbereich sein.",
  "Re-detect": "Neu erkennen",
  "Re-encode": "Neu codieren",
  "Re-encoding": "Wird neu codiert",
  "Read claims from the user info endpoint as well as the ID token.":
    "Liest Claims zusätzlich zum ID-Token auch vom User-Info-Endpunkt.",
  "Ready to suggest games": "Bereit, Spiele vorzuschlagen",
  Reannounce: "Erneut ankündigen",
  "Redirect signed-out visitors to login before they can browse.":
    "Leite abgemeldete Besucher zum Login weiter, bevor sie browsen können.",
  "Register this redirect URI with the provider.":
    "Registriere diese Redirect-URI beim Anbieter.",
  Registration: "Registrierung",
  "Registration, passkeys, browsing access, and single sign-on.":
    "Registrierung, Passkeys, Browsing-Zugriff und Single Sign-on.",
  "Release date": "Erscheinungsdatum",
  Released: "Veröffentlicht",
  Remove: "Entfernen",
  "Remove the saved secret": "Gespeichertes Secret entfernen",
  "Remove tier": "Stufe entfernen",
  "Render node passed to ffmpeg for VA-API encoding.":
    "Render-Node, der ffmpeg für die VA-API-Kodierung übergeben wird.",
  Rendition: "Qualitätsstufe",
  "Rendition ladder": "Qualitätsstufen-Leiter",
  "Require sign-in to browse": "Anmeldung zum Browsen erforderlich",
  "Reserving slot…": "Slot wird reserviert…",
  Role: "Rolle",
  "Role claim": "Rollen-Claim",
  Scopes: "Scopes",
  "Screenshot resolution (megapixels)": "Screenshot-Auflösung (Megapixel)",
  "Screenshot size (MiB)": "Screenshot-Größe (MiB)",
  "Screenshot size and resolution, profile images, game artwork, storage quotas, and upload links.":
    "Screenshot-Größe und -Auflösung, Profilbilder, Spielgrafiken, Speicherkontingente und Upload-Links.",
  "Search games": "Spiele suchen",
  "Secure the authorization flow with Proof Key for Code Exchange.":
    "Sichere den Autorisierungsablauf mit Proof Key for Code Exchange ab.",
  "Send test": "Test senden",
  "Send them this link. It lets them add a passkey and sign in. It works once, for an hour, and you can't see it again after closing this.":
    "Schick der Person diesen Link. Damit kann sie einen Passkey hinzufügen und sich anmelden. Er funktioniert einmal, eine Stunde lang, und wird nach dem Schließen nicht noch einmal angezeigt.",
  "Send this link to the person you're inviting. It works once, for 7 days, and you can't see it again after closing this.":
    "Schick diesen Link der Person, die du einlädst. Er funktioniert einmal, 7 Tage lang, und wird nach dem Schließen nicht noch einmal angezeigt.",
  "Separate scopes with spaces.": "Trenne Scopes mit Leerzeichen.",
  "Set by ALLOY_OIDC_CLIENT_SECRET": "Durch ALLOY_OIDC_CLIENT_SECRET gesetzt",
  "Set by ALLOY_OIDC_ISSUER_URL. You can replace it here; to use the endpoints under Advanced instead, unset the variable.":
    "Durch ALLOY_OIDC_ISSUER_URL gesetzt. Du kannst sie hier ersetzen; um stattdessen die Endpunkte unter „Erweitert“ zu nutzen, entferne die Variable.",
  "Set linked accounts' usernames from the username claim on every sign-in. People can't change them here.":
    "Setzt die Nutzernamen verknüpfter Konten bei jeder Anmeldung aus dem Nutzername-Claim. Sie lassen sich hier nicht ändern.",
  "Sets the role to admin or user on every sign-in.":
    "Setzt die Rolle bei jeder Anmeldung auf admin oder user.",
  "Setup token": "Setup-Token",
  "Show a sloped, scrolling wall of random public clip thumbnails behind the login form.":
    "Zeig hinter dem Login-Formular eine schräge, scrollende Wand aus zufälligen Vorschaubildern öffentlicher Clips.",
  "Show suggested games under the game picker of new uploads.":
    "Zeigt vorgeschlagene Spiele unter der Spielauswahl neuer Uploads.",
  "Show the backdrop": "Hintergrund anzeigen",
  "Show the sign-in button for this provider.":
    "Zeigt die Anmeldeschaltfläche für diesen Anbieter.",
  "Shown on the button as Continue with {name}.":
    "Steht auf der Schaltfläche als „Weiter mit {name}“.",
  "Sign in through an OpenID Connect provider. Empty fields use their default, shown as the placeholder.":
    "Anmeldung über einen OpenID-Connect-Anbieter. Leere Felder nutzen ihren Standard, der als Platzhalter angezeigt wird.",
  "Sign in with {provider} as an account whose {claim} claim is admin. That account becomes the admin here.":
    "Melde dich mit {provider} mit einem Konto an, dessen Claim {claim} den Wert admin hat. Dieses Konto wird hier Admin.",
  "Sign-in stays off until the provider has a client secret.":
    "Die Anmeldung bleibt aus, bis der Anbieter ein Client-Secret hat.",
  "Signing secret": "Signatur-Secret",
  "Single sign-on": "Single Sign-on",
  Slug: "Slug",
  "Software (CPU)": "Software (CPU)",
  "Source clips count toward your quota. Encoded copies do not.":
    "Quell-Clips zählen zu deinem Kontingent. Kodierte Kopien nicht.",
  "SteamGridDB artwork": "SteamGridDB-Bilder",
  "Stereo AAC bitrate applied to every rendition.":
    "Stereo-AAC-Bitrate, die auf jede Qualitätsstufe angewendet wird.",
  Storage: "Speicher",
  "Storage & uploads": "Speicher & Uploads",
  "Storage each new account starts with. Leave empty for unlimited; admins can change it per user.":
    "Speicher, mit dem jedes neue Konto startet. Leer lassen für unbegrenzt; Admins können es pro Nutzer ändern.",
  "Storage quota (GiB)": "Speicherkontingent (GiB)",
  "Storage quota in GiB for new accounts.":
    "Speicherkontingent in GiB für neue Konten.",
  "Suggested accents": "Vorgeschlagene Akzente",
  "Suggestions stay off until it loads. A failed download is retried when you check again after a minute.":
    "Bis dahin bleiben Vorschläge aus. Ein fehlgeschlagener Download wird wiederholt, wenn du nach einer Minute erneut prüfst.",
  "Suggests the username for new accounts, and sets it on every sign-in while usernames are managed.":
    "Schlägt den Nutzernamen für neue Konten vor und setzt ihn bei jeder Anmeldung, solange Nutzernamen verwaltet werden.",
  "Tag people": "Nutzer markieren",
  "Tagged in clip": "Im Clip getaggt",
  "Test delivered": "Test zugestellt",
  "The classifier is fetching a couple hundred megabytes from Hugging Face, which can take a few minutes. Suggestions start working as soon as it finishes, even if you close settings.":
    "Der Klassifikator lädt einige hundert Megabyte von Hugging Face, das kann ein paar Minuten dauern. Vorschläge funktionieren, sobald der Download fertig ist, auch wenn du die Einstellungen schließt.",
  "The classifier that suggests the game of a new upload, and its model.":
    "Der Klassifikator, der das Spiel eines neuen Uploads vorschlägt, und sein Modell.",
  "The first account becomes the admin. Enter the setup token from the server log, or the value of ALLOY_SETUP_TOKEN if you set one.":
    "Das erste Konto wird Admin. Gib den Setup-Token aus dem Server-Log ein oder den Wert von ALLOY_SETUP_TOKEN, falls du einen gesetzt hast.",
  "The game and its artwork will be removed. This can't be undone.":
    "Das Spiel und seine Bilder werden gelöscht. Das kann nicht rückgängig gemacht werden.",
  "The generated wall of clip thumbnails behind the login form.":
    "Die generierte Wand aus Clip-Vorschaubildern hinter dem Anmeldeformular.",
  "The provider's issuer or the full URL of its discovery document.":
    "Der Aussteller des Anbieters oder die vollständige URL seines Discovery-Dokuments.",
  "The selected {backend} encoder isn't available for {codec} on this server.":
    "Der ausgewählte {backend}-Encoder ist für {codec} auf diesem Server nicht verfügbar.",
  "The server's accent color and login backdrop.":
    "Akzentfarbe und Login-Hintergrund des Servers.",
  "The {backend} encoder for {codec} failed its test on this server. Pick another backend or check the GPU drivers.":
    "Der {backend}-Encoder für {codec} hat seinen Test auf diesem Server nicht bestanden. Wähle ein anderes Backend oder prüfe die GPU-Treiber.",
  "This ffmpeg build has no {backend} encoder for {codec}. Pick another backend or install jellyfin-ffmpeg.":
    "Dieser ffmpeg-Build hat keinen {backend}-Encoder für {codec}. Wähle ein anderes Backend oder installiere jellyfin-ffmpeg.",
  "This first account will be assigned the admin role.":
    "Diesem ersten Konto wird die Admin-Rolle zugewiesen.",
  "This game has no SteamGridDB artwork":
    "Dieses Spiel hat keine SteamGridDB-Bilder",
  "This is the status of the saved settings. Save to check yours.":
    "Das ist der Status der gespeicherten Einstellungen. Speichere, um deine Änderungen zu prüfen.",
  "Tiers must differ in height, max FPS, or codec.":
    "Stufen müssen sich in Höhe, max. FPS oder Codec unterscheiden.",
  "Token URL": "Token-URL",
  "Token auth method": "Token-Auth-Methode",
  Top: "Top",
  Transcoding: "Transkodierung",
  "Transparent wordmark": "Transparente Wortmarke",
  "UID claim": "UID-Claim",
  Unban: "Entsperren",
  "Unban user": "Nutzer entsperren",
  "Unban {username}?": "{username} entsperren?",
  Unchanged: "Unverändert",
  Unlimited: "Unbegrenzt",
  Unsaved: "Nicht gespeichert",
  "Update role and storage quota for {username}.":
    "Aktualisiere Rolle und Speicherkontingent für {username}.",
  "Upload limits": "Upload-Limits",
  "Upload link lifetime (minutes)": "Gültigkeit von Upload-Links (Minuten)",
  "Use an http or https URL.": "Verwende eine http- oder https-URL.",
  "Use at most {count} characters.": "Verwende höchstens {count} Zeichen.",
  "Use owner/name, optionally followed by @revision, or a plain name. Only letters, digits, dots, dashes and underscores.":
    "Verwende owner/name, optional gefolgt von @revision, oder einen einfachen Namen. Nur Buchstaben, Ziffern, Punkte, Binde- und Unterstriche.",
  "Use the default, {model}": "Standard verwenden: {model}",
  "Use the secret from the environment": "Secret aus der Umgebung verwenden",
  "Use this {label} artwork": "Dieses Bild für {label} verwenden",
  "Used to sign each payload so your endpoint can verify it.":
    "Wird verwendet, um jede Nutzlast zu signieren, damit dein Endpunkt sie verifizieren kann.",
  "User info URL": "Userinfo-URL",
  "Username claim": "Nutzername-Claim",
  "VA-API": "VA-API",
  "VA-API device": "VA-API-Gerät",
  "Verify that you run this server":
    "Bestätige, dass du diesen Server betreibst",
  "Video codec": "Videocodec",
  "Video codec, hardware acceleration, quality, audio, and the rendition ladder for new uploads.":
    "Videocodec, Hardware-Beschleunigung, Qualität, Audio und die Qualitätsstufen-Leiter für neue Uploads.",
  "View on Hugging Face": "Auf Hugging Face ansehen",
  Webhooks: "Webhooks",
  "When someone uploads a clip, Alloy sends a few of its frames to an alloy-ml classifier and suggests the games it recognizes.":
    "Beim Hochladen eines Clips schickt Alloy einige seiner Frames an einen alloy-ml-Klassifikator und schlägt die erkannten Spiele vor.",
  "Where alloy-ml listens. Leave empty to turn suggestions off.":
    "Wo alloy-ml erreichbar ist. Leer lassen, um Vorschläge auszuschalten.",
  "Who can create an account and how they authenticate.":
    "Wer ein Konto erstellen kann und wie die Anmeldung erfolgt.",
  "Whoever opens the link can add a passkey to this account and sign in. It replaces any earlier link for this account.":
    "Wer den Link öffnet, kann diesem Konto einen Passkey hinzufügen und sich anmelden. Er ersetzt jeden früheren Link für dieses Konto.",
  "Your endpoint receives a signed JSON payload.":
    "Dein Endpunkt erhält eine signierte JSON-Nutzlast.",
  "e.g. #clips": "z. B. #clips",
  "ffmpeg not detected": "ffmpeg nicht erkannt",
  fps: "fps",
  kbps: "kbps",
  "{codec} isn't available with {backend} on this server.":
    "{codec} ist auf diesem Server nicht mit {backend} verfügbar.",
  "{kbps} kbps": "{kbps} kbps",
  "{model} · recognizes {games}": "{model} · erkennt {games}",
  "{model} · recognizes {games} · trained {date}":
    "{model} · erkennt {games} · trainiert am {date}",
  "{provider} renders the clip link as a playable preview.":
    "{provider} zeigt den Clip-Link als abspielbare Vorschau an.",
} satisfies TranslationCatalog
