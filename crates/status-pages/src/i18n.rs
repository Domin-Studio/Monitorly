//! Built-in page wording. Text entered by page owners is never translated.

macro_rules! labels {
    ($($name:ident: [$($t:literal),+ $(,)?]),+ $(,)?) => {
        pub struct Labels { $(pub $name: &'static str),+ }
        impl Labels {
            fn at(i: usize) -> Self {
                Self { $($name: [$($t),+][i]),+ }
            }
        }
    };
}

const LANGUAGES: [&str; 8] = ["en", "de", "fr", "es", "pl", "nl", "pt", "it"];

/// Index of the closest supported language; English when unknown.
pub fn language_index(tag: &str) -> usize {
    let primary = tag.split(['-', '_']).next().unwrap_or_default().to_ascii_lowercase();
    LANGUAGES.iter().position(|l| *l == primary).unwrap_or(0)
}

/// Labels for a BCP 47 tag.
pub fn labels(tag: &str) -> Labels {
    Labels::at(language_index(tag))
}

/// Fills `{}` in a label.
pub fn fill(label: &str, value: impl std::fmt::Display) -> String {
    label.replacen("{}", &value.to_string(), 1)
}

labels! {
    all_up: ["All systems operational", "Alle Systeme funktionieren", "Tous les systèmes sont opérationnels", "Todos los sistemas funcionan", "Wszystkie systemy działają", "Alle systemen werken", "Todos os sistemas estão operacionais", "Tutti i sistemi sono operativi"],
    some_degraded: ["Some systems are degraded", "Einige Systeme sind beeinträchtigt", "Certains systèmes sont dégradés", "Algunos sistemas están degradados", "Niektóre systemy działają gorzej", "Sommige systemen werken minder goed", "Alguns sistemas estão degradados", "Alcuni sistemi sono degradati"],
    some_down: ["Some systems are down", "Einige Systeme sind ausgefallen", "Certains systèmes sont en panne", "Algunos sistemas están caídos", "Niektóre systemy nie działają", "Sommige systemen liggen plat", "Alguns sistemas estão indisponíveis", "Alcuni sistemi non sono disponibili"],
    all_down: ["All systems are down", "Alle Systeme sind ausgefallen", "Tous les systèmes sont en panne", "Todos los sistemas están caídos", "Żaden system nie działa", "Alle systemen liggen plat", "Todos os sistemas estão indisponíveis", "Nessun sistema è disponibile"],
    in_maintenance: ["Maintenance in progress", "Wartung läuft", "Maintenance en cours", "Mantenimiento en curso", "Trwają prace serwisowe", "Onderhoud bezig", "Manutenção em curso", "Manutenzione in corso"],
    waiting: ["Waiting for the first results", "Warten auf erste Ergebnisse", "En attente des premiers résultats", "Esperando los primeros resultados", "Oczekiwanie na pierwsze wyniki", "Wachten op de eerste resultaten", "A aguardar os primeiros resultados", "In attesa dei primi risultati"],
    all_paused: ["Monitoring is paused", "Überwachung ist pausiert", "La surveillance est en pause", "La monitorización está en pausa", "Monitorowanie jest wstrzymane", "Monitoring is gepauzeerd", "A monitorização está em pausa", "Il monitoraggio è in pausa"],
    up: ["Operational", "Funktioniert", "Opérationnel", "Operativo", "Działa", "Werkt", "Operacional", "Operativo"],
    degraded: ["Degraded", "Beeinträchtigt", "Dégradé", "Degradado", "Pogorszone działanie", "Verminderd", "Degradado", "Degradato"],
    down: ["Down", "Ausgefallen", "En panne", "Caído", "Nie działa", "Storing", "Indisponível", "Non disponibile"],
    maintenance: ["Maintenance", "Wartung", "Maintenance", "Mantenimiento", "Prace serwisowe", "Onderhoud", "Manutenção", "Manutenzione"],
    pending: ["Pending", "Ausstehend", "En attente", "Pendiente", "Oczekuje", "In afwachting", "Pendente", "In attesa"],
    paused: ["Paused", "Pausiert", "En pause", "En pausa", "Wstrzymane", "Gepauzeerd", "Em pausa", "In pausa"],
    updated: ["Updated {}", "Aktualisiert {}", "Mis à jour {}", "Actualizado {}", "Zaktualizowano {}", "Bijgewerkt {}", "Atualizado {}", "Aggiornato {}"],
    services: ["Services", "Dienste", "Services", "Servicios", "Usługi", "Diensten", "Serviços", "Servizi"],
    service: ["Service", "Dienst", "Service", "Servicio", "Usługa", "Dienst", "Serviço", "Servizio"],
    uptime: ["Uptime", "Verfügbarkeit", "Disponibilité", "Disponibilidad", "Dostępność", "Beschikbaarheid", "Disponibilidade", "Disponibilità"],
    days_ago: ["{} days ago", "Vor {} Tagen", "Il y a {} jours", "Hace {} días", "{} dni temu", "{} dagen geleden", "Há {} dias", "{} giorni fa"],
    today: ["Today", "Heute", "Aujourd’hui", "Hoy", "Dzisiaj", "Vandaag", "Hoje", "Oggi"],
    no_downtime: ["no downtime", "keine Ausfallzeit", "aucune interruption", "sin caídas", "bez przestojów", "geen uitval", "sem interrupções", "nessuna interruzione"],
    no_data: ["no data", "keine Daten", "aucune donnée", "sin datos", "brak danych", "geen gegevens", "sem dados", "nessun dato"],
    down_for: ["down for {}", "{} ausgefallen", "en panne pendant {}", "caído durante {}", "przestój {}", "{} uitval", "indisponível durante {}", "non disponibile per {}"],
    last_24h: ["Last 24 hours", "Letzte 24 Stunden", "Dernières 24 heures", "Últimas 24 horas", "Ostatnie 24 godziny", "Afgelopen 24 uur", "Últimas 24 horas", "Ultime 24 ore"],
    last_days: ["Last {} days", "Letzte {} Tage", "{} derniers jours", "Últimos {} días", "Ostatnie {} dni", "Afgelopen {} dagen", "Últimos {} dias", "Ultimi {} giorni"],
    response_time: ["Response time", "Antwortzeit", "Temps de réponse", "Tiempo de respuesta", "Czas odpowiedzi", "Responstijd", "Tempo de resposta", "Tempo di risposta"],
    average: ["Average", "Durchschnitt", "Moyenne", "Media", "Średnia", "Gemiddeld", "Média", "Media"],
    peak: ["Peak", "Spitze", "Maximum", "Máximo", "Maksimum", "Piek", "Máximo", "Massimo"],
    active_incidents: ["Active incidents", "Aktive Störungen", "Incidents en cours", "Incidentes activos", "Aktywne incydenty", "Actieve incidenten", "Incidentes ativos", "Incidenti in corso"],
    no_active: ["No active incidents.", "Keine aktiven Störungen.", "Aucun incident en cours.", "No hay incidentes activos.", "Brak aktywnych incydentów.", "Geen actieve incidenten.", "Sem incidentes ativos.", "Nessun incidente in corso."],
    history: ["Incident history", "Störungsverlauf", "Historique des incidents", "Historial de incidentes", "Historia incydentów", "Incidentgeschiedenis", "Histórico de incidentes", "Cronologia degli incidenti"],
    no_incidents: ["No incidents", "Keine Störungen", "Aucun incident", "Sin incidentes", "Brak incydentów", "Geen incidenten", "Sem incidentes", "Nessun incidente"],
    no_incidents_days: ["No incidents in the last {} days.", "Keine Störungen in den letzten {} Tagen.", "Aucun incident au cours des {} derniers jours.", "Sin incidentes en los últimos {} días.", "Brak incydentów w ciągu ostatnich {} dni.", "Geen incidenten in de afgelopen {} dagen.", "Sem incidentes nos últimos {} dias.", "Nessun incidente negli ultimi {} giorni."],
    investigating: ["Investigating", "Wird untersucht", "Analyse en cours", "Investigando", "Badanie problemu", "In onderzoek", "Em investigação", "In analisi"],
    identified: ["Identified", "Ursache gefunden", "Cause identifiée", "Identificado", "Zidentyfikowano", "Oorzaak gevonden", "Identificado", "Causa individuata"],
    monitoring: ["Monitoring", "Unter Beobachtung", "Sous surveillance", "En observación", "Obserwacja", "Wordt gevolgd", "Em observação", "In osservazione"],
    resolved: ["Resolved", "Behoben", "Résolu", "Resuelto", "Rozwiązano", "Opgelost", "Resolvido", "Risolto"],
    minor: ["Minor", "Gering", "Mineur", "Leve", "Drobny", "Klein", "Ligeiro", "Lieve"],
    major: ["Major", "Erheblich", "Majeur", "Grave", "Poważny", "Groot", "Grave", "Grave"],
    critical: ["Critical", "Kritisch", "Critique", "Crítico", "Krytyczny", "Kritiek", "Crítico", "Critico"],
    affects: ["Affects {}", "Betrifft {}", "Concerne {}", "Afecta a {}", "Dotyczy: {}", "Betreft {}", "Afeta {}", "Riguarda {}"],
    earlier_updates: ["Earlier updates ({})", "Frühere Meldungen ({})", "Messages précédents ({})", "Actualizaciones anteriores ({})", "Wcześniejsze aktualizacje ({})", "Eerdere updates ({})", "Atualizações anteriores ({})", "Aggiornamenti precedenti ({})"],
    lasted: ["Lasted {}", "Dauer: {}", "Durée : {}", "Duración: {}", "Czas trwania: {}", "Duur: {}", "Duração: {}", "Durata: {}"],
    started: ["Started {}", "Begonnen {}", "Début : {}", "Inicio: {}", "Początek: {}", "Begonnen {}", "Início: {}", "Inizio: {}"],
    scheduled_maintenance: ["Scheduled maintenance", "Geplante Wartung", "Maintenance planifiée", "Mantenimiento programado", "Planowane prace serwisowe", "Gepland onderhoud", "Manutenção programada", "Manutenzione programmata"],
    no_maintenance: ["No maintenance is scheduled.", "Keine Wartung geplant.", "Aucune maintenance planifiée.", "No hay mantenimiento programado.", "Brak planowanych prac.", "Geen onderhoud gepland.", "Nenhuma manutenção programada.", "Nessuna manutenzione programmata."],
    scheduled: ["Scheduled", "Geplant", "Planifié", "Programado", "Zaplanowano", "Gepland", "Programado", "Programmato"],
    in_progress: ["In progress", "Läuft", "En cours", "En curso", "W toku", "Bezig", "Em curso", "In corso"],
    completed: ["Completed", "Abgeschlossen", "Terminé", "Completado", "Zakończono", "Voltooid", "Concluído", "Completato"],
    cancelled: ["Cancelled", "Abgesagt", "Annulé", "Cancelado", "Anulowano", "Geannuleerd", "Cancelado", "Annullato"],
    active: ["Active", "Aktiv", "Actif", "Activo", "Aktywny", "Actief", "Ativo", "Attivo"],
    incident: ["Incident", "Störung", "Incident", "Incidente", "Incydent", "Incident", "Incidente", "Incidente"],
    announcements: ["Provider announcements", "Meldungen der Anbieter", "Annonces des fournisseurs", "Avisos de proveedores", "Komunikaty dostawców", "Meldingen van aanbieders", "Avisos de fornecedores", "Avvisi dei fornitori"],
    email: ["Email", "E-Mail", "E-mail", "Correo", "E-mail", "E-mail", "E-mail", "Email"],
    phone: ["Phone", "Telefon", "Téléphone", "Teléfono", "Telefon", "Telefoon", "Telefone", "Telefono"],
    website: ["Website", "Website", "Site web", "Sitio web", "Strona", "Website", "Site", "Sito web"],
    social: ["Social links", "Soziale Netzwerke", "Réseaux sociaux", "Redes sociales", "Media społecznościowe", "Sociale media", "Redes sociais", "Social"],
    navigation: ["Main links", "Hauptlinks", "Liens principaux", "Enlaces principales", "Główne odnośniki", "Hoofdlinks", "Ligações principais", "Link principali"],
    footer: ["Footer links", "Links in der Fußzeile", "Liens de pied de page", "Enlaces del pie", "Odnośniki w stopce", "Voettekstlinks", "Ligações do rodapé", "Link a piè di pagina"],
    subscribe: ["Subscribe", "Abonnieren", "S’abonner", "Suscribirse", "Subskrybuj", "Abonneren", "Subscrever", "Iscriviti"],
    subscribe_note: ["Get an email when an incident is opened, updated or resolved.", "Sie erhalten eine E-Mail, wenn eine Störung eröffnet, aktualisiert oder behoben wird.", "Recevez un e-mail à l’ouverture, à la mise à jour et à la résolution d’un incident.", "Recibe un correo cuando se abra, actualice o resuelva un incidente.", "Otrzymasz e-mail, gdy incydent zostanie zgłoszony, zaktualizowany lub rozwiązany.", "Ontvang een e-mail wanneer een incident wordt geopend, bijgewerkt of opgelost.", "Receba um e-mail quando um incidente for aberto, atualizado ou resolvido.", "Ricevi un’email quando un incidente viene aperto, aggiornato o risolto."],
    email_address: ["Email address", "E-Mail-Adresse", "Adresse e-mail", "Correo electrónico", "Adres e-mail", "E-mailadres", "Endereço de e-mail", "Indirizzo email"],
    feed: ["Atom feed", "Atom-Feed", "Flux Atom", "Canal Atom", "Kanał Atom", "Atom-feed", "Feed Atom", "Feed Atom"],
    protected: ["This page is protected", "Diese Seite ist geschützt", "Cette page est protégée", "Esta página está protegida", "Ta strona jest chroniona", "Deze pagina is beveiligd", "Esta página está protegida", "Questa pagina è protetta"],
    password: ["Password", "Passwort", "Mot de passe", "Contraseña", "Hasło", "Wachtwoord", "Palavra-passe", "Password"],
    view_page: ["View status page", "Statusseite anzeigen", "Afficher la page", "Ver la página", "Pokaż stronę", "Statuspagina bekijken", "Ver a página", "Visualizza la pagina"],
    powered_by: ["Powered by", "Betrieben mit", "Propulsé par", "Con tecnología de", "Obsługiwane przez", "Mogelijk gemaakt door", "Com tecnologia", "Realizzato con"],
    skip: ["Skip to content", "Zum Inhalt springen", "Aller au contenu", "Ir al contenido", "Przejdź do treści", "Naar de inhoud", "Ir para o conteúdo", "Vai al contenuto"],
    your_time: ["{} in your time zone", "{} in Ihrer Zeitzone", "{} dans votre fuseau horaire", "{} en tu zona horaria", "{} w Twojej strefie czasowej", "{} in uw tijdzone", "{} no seu fuso horário", "{} nel tuo fuso orario"],
}

pub const MONTHS: [[&str; 12]; 8] = [
    [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ],
    [
        "Januar",
        "Februar",
        "März",
        "April",
        "Mai",
        "Juni",
        "Juli",
        "August",
        "September",
        "Oktober",
        "November",
        "Dezember",
    ],
    [
        "janvier",
        "février",
        "mars",
        "avril",
        "mai",
        "juin",
        "juillet",
        "août",
        "septembre",
        "octobre",
        "novembre",
        "décembre",
    ],
    [
        "enero",
        "febrero",
        "marzo",
        "abril",
        "mayo",
        "junio",
        "julio",
        "agosto",
        "septiembre",
        "octubre",
        "noviembre",
        "diciembre",
    ],
    [
        "stycznia",
        "lutego",
        "marca",
        "kwietnia",
        "maja",
        "czerwca",
        "lipca",
        "sierpnia",
        "września",
        "października",
        "listopada",
        "grudnia",
    ],
    [
        "januari",
        "februari",
        "maart",
        "april",
        "mei",
        "juni",
        "juli",
        "augustus",
        "september",
        "oktober",
        "november",
        "december",
    ],
    [
        "janeiro",
        "fevereiro",
        "março",
        "abril",
        "maio",
        "junho",
        "julho",
        "agosto",
        "setembro",
        "outubro",
        "novembro",
        "dezembro",
    ],
    [
        "gennaio",
        "febbraio",
        "marzo",
        "aprile",
        "maggio",
        "giugno",
        "luglio",
        "agosto",
        "settembre",
        "ottobre",
        "novembre",
        "dicembre",
    ],
];

pub const MONTHS_SHORT: [[&str; 12]; 8] = [
    ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
    ["Jan.", "Feb.", "März", "Apr.", "Mai", "Juni", "Juli", "Aug.", "Sept.", "Okt.", "Nov.", "Dez."],
    ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."],
    ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic"],
    ["sty", "lut", "mar", "kwi", "maj", "cze", "lip", "sie", "wrz", "paź", "lis", "gru"],
    ["jan", "feb", "mrt", "apr", "mei", "jun", "jul", "aug", "sep", "okt", "nov", "dec"],
    ["jan.", "fev.", "mar.", "abr.", "mai.", "jun.", "jul.", "ago.", "set.", "out.", "nov.", "dez."],
    ["gen", "feb", "mar", "apr", "mag", "giu", "lug", "ago", "set", "ott", "nov", "dic"],
];

/// Unit symbol for days; hours, minutes and seconds use the international `h`, `min` and `s`.
pub const DAY_UNIT: [&str; 8] = ["d", "Tg.", "j", "d", "d", "d", "d", "g"];
