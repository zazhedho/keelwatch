use std::collections::HashSet;

use domain::monitor::{Alert, AlertKind, ErrorKind};
use domain::shared::Language;
use time::OffsetDateTime;

pub fn alert_email(language: Language, alerts: &[Alert]) -> (String, String) {
    let recovered = alerts
        .iter()
        .filter(|alert| alert.kind == AlertKind::Recovered)
        .map(|alert| alert.incident_id)
        .collect::<HashSet<_>>();
    let visible = alerts
        .iter()
        .filter(|alert| alert.kind != AlertKind::Down || !recovered.contains(&alert.incident_id))
        .collect::<Vec<_>>();
    let down = visible
        .iter()
        .filter(|alert| alert.kind == AlertKind::Down)
        .count();
    let recovered = visible.len() - down;
    let subject = match (visible.as_slice(), language) {
        ([alert], _) => alert_title(language, alert),
        ([], Language::En) => "Keelwatch: no status changes".to_owned(),
        ([], Language::Id) => "Keelwatch: tidak ada perubahan".to_owned(),
        (_, Language::En) => {
            let services = if down == 1 { "service" } else { "services" };
            format!("Keelwatch: {down} {services} down, {recovered} recovered")
        }
        (_, Language::Id) => format!("Keelwatch: {down} layanan mati, {recovered} pulih"),
    };
    let mut body = String::from(match language {
        Language::En => "Keelwatch detected changes in service status.\n\n",
        Language::Id => "Keelwatch mendeteksi perubahan status layanan.\n\n",
    });
    for alert in visible {
        let title = alert_title(language, alert);
        let started = wib(language, alert.started_at);
        let cause = cause(language, alert.error, alert.status_code);
        let line = match (alert.kind, language) {
            (AlertKind::Down, Language::En) => format!("{title} — {cause} (since {started}).\n"),
            (AlertKind::Down, Language::Id) => format!("{title} — {cause} (mulai {started}).\n"),
            (AlertKind::Recovered, language) => {
                let ended = alert.ended_at.unwrap_or(alert.started_at);
                let duration = downtime(language, alert.started_at, ended);
                let ended = wib(language, ended);
                match language {
                    Language::En => format!(
                        "{title} — {cause}; down for {duration} (started {started}, recovered {ended}).\n"
                    ),
                    Language::Id => format!(
                        "{title} — {cause}; mati selama {duration} (mulai {started}, pulih {ended}).\n"
                    ),
                }
            }
        };
        body.push_str(&line);
    }
    (subject, body)
}

fn alert_title(language: Language, alert: &Alert) -> String {
    let (prefix, on) = match (language, alert.kind) {
        (Language::En, AlertKind::Down) => ("Down", "on"),
        (Language::En, AlertKind::Recovered) => ("Recovered", "on"),
        (Language::Id, AlertKind::Down) => ("Mati", "di"),
        (Language::Id, AlertKind::Recovered) => ("Pulih", "di"),
    };
    let monitor = clean_name(&alert.monitor);
    let machine = clean_name(&alert.machine);
    format!("{prefix}: {monitor} {on} {machine}")
}

fn clean_name(name: &str) -> String {
    name.chars()
        .map(|character| {
            if character.is_control() || matches!(character, '\u{2028}' | '\u{2029}') {
                ' '
            } else {
                character
            }
        })
        .collect()
}

fn cause(language: Language, error: ErrorKind, status_code: Option<u16>) -> String {
    let reason = match (language, error) {
        (Language::En, ErrorKind::Dns) => "could not resolve the address",
        (Language::En, ErrorKind::Connect) => "could not connect",
        (Language::En, ErrorKind::Tls) => "secure connection (TLS) failed",
        (Language::En, ErrorKind::Timeout) => "did not respond within 10 seconds",
        (Language::En, ErrorKind::Status) => {
            return match status_code {
                Some(status) => format!("returned status {status}"),
                None => "returned an unknown status code".to_owned(),
            };
        }
        (Language::En, ErrorKind::BlockedAddress) => "the address points to an internal network",
        (Language::Id, ErrorKind::Dns) => "nama alamat tidak ditemukan",
        (Language::Id, ErrorKind::Connect) => "tidak bisa disambungi",
        (Language::Id, ErrorKind::Tls) => "sambungan aman (TLS) gagal",
        (Language::Id, ErrorKind::Timeout) => "tidak menjawab dalam 10 detik",
        (Language::Id, ErrorKind::Status) => {
            return match status_code {
                Some(status) => format!("menjawab dengan kode {status}"),
                None => "menjawab dengan kode tidak diketahui".to_owned(),
            };
        }
        (Language::Id, ErrorKind::BlockedAddress) => "alamatnya mengarah ke jaringan internal",
    };
    reason.to_owned()
}

fn downtime(language: Language, started: OffsetDateTime, ended: OffsetDateTime) -> String {
    let seconds = (ended - started).whole_seconds().max(0);
    if seconds < 60 {
        return match language {
            Language::En => "less than 1 minute",
            Language::Id => "kurang dari 1 menit",
        }
        .to_owned();
    }
    let minutes = seconds / 60;
    let hours = minutes / 60;
    let minutes = minutes % 60;
    let hours_unit = match (language, hours) {
        (Language::En, 1) => "hour",
        (Language::En, _) => "hours",
        (Language::Id, _) => "jam",
    };
    let minutes_unit = match (language, minutes) {
        (Language::En, 1) => "minute",
        (Language::En, _) => "minutes",
        (Language::Id, _) => "menit",
    };
    match (hours, minutes) {
        (0, minutes) => format!("{minutes} {minutes_unit}"),
        (hours, 0) => format!("{hours} {hours_unit}"),
        (hours, minutes) => format!("{hours} {hours_unit} {minutes} {minutes_unit}"),
    }
}

fn wib(language: Language, utc: OffsetDateTime) -> String {
    const ENGLISH: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    const INDONESIAN: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des",
    ];
    let (months, separator) = match language {
        Language::En => (ENGLISH, ':'),
        Language::Id => (INDONESIAN, '.'),
    };
    let local = utc.to_offset(time::macros::offset!(+7));
    format!(
        "{} {} {} {:02}{separator}{:02} WIB",
        local.day(),
        months[usize::from(local.month() as u8 - 1)],
        local.year(),
        local.hour(),
        local.minute(),
    )
}

#[cfg(test)]
mod tests {
    use domain::monitor::{Alert, AlertKind, ErrorKind};
    use domain::shared::Language;
    use time::macros::datetime;
    use uuid::Uuid;

    use super::{alert_email, wib};

    fn down(machine: &str, monitor: &str, error: ErrorKind) -> Alert {
        Alert {
            id: Uuid::from_u128(1),
            incident_id: Uuid::from_u128(1),
            kind: AlertKind::Down,
            machine: machine.to_owned(),
            monitor: monitor.to_owned(),
            error,
            status_code: None,
            started_at: datetime!(2026-12-31 7:05 UTC),
            ended_at: None,
        }
    }

    fn recovered(machine: &str, monitor: &str) -> Alert {
        Alert {
            id: Uuid::from_u128(2),
            incident_id: Uuid::from_u128(2),
            kind: AlertKind::Recovered,
            machine: machine.to_owned(),
            monitor: monitor.to_owned(),
            error: ErrorKind::Timeout,
            status_code: None,
            started_at: datetime!(2026-12-31 7:05 UTC),
            ended_at: Some(datetime!(2026-12-31 8:17 UTC)),
        }
    }

    #[test]
    fn english_alerts_use_wib_and_keep_cleaned_names() {
        let mut failure = down("VPS\u{2028}Utama", "Toko\rPrima", ErrorKind::Status);
        failure.status_code = Some(503);
        failure.started_at = datetime!(2027-01-01 1:05 UTC);
        let recovery = recovered("VPS", "Kasir");
        let (subject, body) = alert_email(Language::En, std::slice::from_ref(&failure));
        assert_eq!(subject, "Down: Toko Prima on VPS Utama");
        assert!(body.contains("returned status 503"));
        assert!(body.contains("1 Jan 2027 08:05 WIB"));
        let (subject, body) = alert_email(Language::En, std::slice::from_ref(&recovery));
        assert_eq!(subject, "Recovered: Kasir on VPS");
        assert!(body.contains("1 hour 12 minutes"));
        let (subject, _) = alert_email(Language::En, &[failure, recovery]);
        assert_eq!(subject, "Keelwatch: 1 service down, 1 recovered");
    }

    #[test]
    fn one_down_alert() {
        let (subject, body) = alert_email(
            Language::Id,
            &[down("VPS Utama", "Toko", ErrorKind::Timeout)],
        );
        assert_eq!(subject, "Mati: Toko di VPS Utama");
        assert!(body.contains("tidak menjawab dalam 10 detik"));
        assert!(body.contains("31 Des 2026 14.05 WIB"));
    }

    #[test]
    fn several_alerts_share_one_email() {
        let (subject, _) = alert_email(
            Language::Id,
            &[
                down("VPS Utama", "Toko", ErrorKind::Timeout),
                down("VPS Cadangan", "Kasir", ErrorKind::Connect),
                recovered("VPS Lain", "Inventaris"),
            ],
        );
        assert_eq!(subject, "Keelwatch: 2 layanan mati, 1 pulih");
    }

    #[test]
    fn a_recovery_says_how_long_it_was_down() {
        let (_, body) = alert_email(Language::Id, &[recovered("VPS Utama", "Toko")]);
        assert!(body.contains("mati selama 1 jam 12 menit"));
    }

    #[test]
    fn names_cannot_add_header_lines() {
        let (subject, body) = alert_email(
            Language::Id,
            &[down("VPS\r\nBcc: x", "Toko\r\nBcc: x", ErrorKind::Timeout)],
        );
        assert!(!subject.contains(['\r', '\n']));
        assert!(!body.contains('\0'));
        assert!(body.lines().all(|line| !line.starts_with("Bcc:")));
        assert_eq!(subject.lines().count(), 1);
    }

    #[test]
    fn names_replace_controls_and_unicode_line_separators_with_spaces() {
        let alert = down(
            "VPS\u{2028}Utama\u{2029}Node\u{0007}A",
            "Toko\u{0000}Prima",
            ErrorKind::Timeout,
        );
        let (subject, body) = alert_email(Language::Id, &[alert]);
        assert_eq!(subject, "Mati: Toko Prima di VPS Utama Node A");
        assert!(body.contains("Mati: Toko Prima di VPS Utama Node A"));
    }

    #[test]
    fn wib_uses_utc_plus_seven_across_offsets_and_years() {
        assert_eq!(
            wib(Language::Id, datetime!(2026-12-31 17:30 UTC)),
            "1 Jan 2027 00.30 WIB"
        );
        assert_eq!(
            wib(Language::Id, datetime!(2027-01-01 00:30 +03:00)),
            "1 Jan 2027 04.30 WIB"
        );
    }

    #[test]
    fn short_outages_are_less_than_one_minute() {
        let mut alert = recovered("VPS Utama", "Toko");
        alert.started_at = datetime!(2026-12-31 7:05 UTC);
        alert.ended_at = Some(datetime!(2026-12-31 7:05:30 UTC));
        let (_, body) = alert_email(Language::Id, &[alert]);
        assert!(body.contains("mati selama kurang dari 1 menit"));
    }

    #[test]
    fn a_recovery_replaces_the_down_alert_for_the_same_incident() {
        let down = down("VPS Utama", "Toko", ErrorKind::Timeout);
        let recovered = Alert {
            incident_id: down.incident_id,
            ..recovered("VPS Utama", "Toko")
        };
        let (subject, body) = alert_email(Language::Id, &[down, recovered]);
        assert_eq!(subject, "Pulih: Toko di VPS Utama");
        assert_eq!(body.matches("Pulih:").count(), 1);
        assert_eq!(body.matches("Mati:").count(), 0);
    }

    #[test]
    fn failure_causes_use_plain_indonesian_sentences() {
        for (error, status, cause) in [
            (ErrorKind::Dns, None, "nama alamat tidak ditemukan"),
            (ErrorKind::Connect, None, "tidak bisa disambungi"),
            (ErrorKind::Tls, None, "sambungan aman (TLS) gagal"),
            (ErrorKind::Timeout, None, "tidak menjawab dalam 10 detik"),
            (ErrorKind::Status, Some(503), "menjawab dengan kode 503"),
            (
                ErrorKind::BlockedAddress,
                None,
                "alamatnya mengarah ke jaringan internal",
            ),
        ] {
            let mut alert = down("VPS Utama", "Toko", error);
            alert.status_code = status;
            let (_, body) = alert_email(Language::Id, &[alert]);
            assert!(body.contains(cause));
        }
    }
}
