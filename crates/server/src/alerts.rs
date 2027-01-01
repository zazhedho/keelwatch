use std::collections::HashSet;

use domain::monitor::{Alert, AlertKind, ErrorKind};
use time::OffsetDateTime;

pub fn alert_email(alerts: &[Alert]) -> (String, String) {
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
    let subject = match visible.as_slice() {
        [alert] => format!(
            "{}: {} di {}",
            if alert.kind == AlertKind::Down {
                "Mati"
            } else {
                "Pulih"
            },
            clean_name(&alert.monitor),
            clean_name(&alert.machine),
        ),
        [] => "Keelwatch: tidak ada perubahan".to_owned(),
        _ => format!("Keelwatch: {down} layanan mati, {recovered} pulih"),
    };
    let mut body = String::from("Keelwatch mendeteksi perubahan status layanan.\n\n");
    for alert in visible {
        let monitor = clean_name(&alert.monitor);
        let machine = clean_name(&alert.machine);
        let started = wib(alert.started_at);
        let cause = cause(alert.error, alert.status_code);
        match alert.kind {
            AlertKind::Down => {
                body.push_str(&format!(
                    "Mati: {monitor} di {machine} — {cause} (mulai {started}).\n"
                ));
            }
            AlertKind::Recovered => {
                let ended = alert.ended_at.unwrap_or(alert.started_at);
                body.push_str(&format!(
                    "Pulih: {monitor} di {machine} — {cause}; mati selama {} (mulai {started}, pulih {}).\n",
                    downtime(alert.started_at, ended),
                    wib(ended),
                ));
            }
        }
    }
    (subject, body)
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

fn cause(error: ErrorKind, status_code: Option<u16>) -> String {
    match error {
        ErrorKind::Dns => "nama alamat tidak ditemukan".to_owned(),
        ErrorKind::Connect => "tidak bisa disambungi".to_owned(),
        ErrorKind::Tls => "sambungan aman (TLS) gagal".to_owned(),
        ErrorKind::Timeout => "tidak menjawab dalam 10 detik".to_owned(),
        ErrorKind::Status => match status_code {
            Some(status) => format!("menjawab dengan kode {status}"),
            None => "menjawab dengan kode tidak diketahui".to_owned(),
        },
        ErrorKind::BlockedAddress => "alamatnya mengarah ke jaringan internal".to_owned(),
    }
}

fn downtime(started: OffsetDateTime, ended: OffsetDateTime) -> String {
    let seconds = (ended - started).whole_seconds().max(0);
    if seconds < 60 {
        return "kurang dari 1 menit".to_owned();
    }
    let minutes = seconds / 60;
    let hours = minutes / 60;
    let minutes = minutes % 60;
    match (hours, minutes) {
        (0, minutes) => format!("{minutes} menit"),
        (hours, 0) => format!("{hours} jam"),
        (hours, minutes) => format!("{hours} jam {minutes} menit"),
    }
}

fn wib(utc: OffsetDateTime) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des",
    ];
    let local = utc.to_offset(time::macros::offset!(+7));
    format!(
        "{} {} {} {:02}.{:02} WIB",
        local.day(),
        MONTHS[usize::from(local.month() as u8 - 1)],
        local.year(),
        local.hour(),
        local.minute(),
    )
}

#[cfg(test)]
mod tests {
    use domain::monitor::{Alert, AlertKind, ErrorKind};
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
    fn one_down_alert() {
        let (subject, body) = alert_email(&[down("VPS Utama", "Toko", ErrorKind::Timeout)]);
        assert_eq!(subject, "Mati: Toko di VPS Utama");
        assert!(body.contains("tidak menjawab dalam 10 detik"));
        assert!(body.contains("31 Des 2026 14.05 WIB"));
    }

    #[test]
    fn several_alerts_share_one_email() {
        let (subject, _) = alert_email(&[
            down("VPS Utama", "Toko", ErrorKind::Timeout),
            down("VPS Cadangan", "Kasir", ErrorKind::Connect),
            recovered("VPS Lain", "Inventaris"),
        ]);
        assert_eq!(subject, "Keelwatch: 2 layanan mati, 1 pulih");
    }

    #[test]
    fn a_recovery_says_how_long_it_was_down() {
        let (_, body) = alert_email(&[recovered("VPS Utama", "Toko")]);
        assert!(body.contains("mati selama 1 jam 12 menit"));
    }

    #[test]
    fn names_cannot_add_header_lines() {
        let (subject, body) =
            alert_email(&[down("VPS\r\nBcc: x", "Toko\r\nBcc: x", ErrorKind::Timeout)]);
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
        let (subject, body) = alert_email(&[alert]);
        assert_eq!(subject, "Mati: Toko Prima di VPS Utama Node A");
        assert!(body.contains("Mati: Toko Prima di VPS Utama Node A"));
    }

    #[test]
    fn wib_uses_utc_plus_seven_across_offsets_and_years() {
        assert_eq!(wib(datetime!(2026-12-31 17:30 UTC)), "1 Jan 2027 00.30 WIB");
        assert_eq!(
            wib(datetime!(2027-01-01 00:30 +03:00)),
            "1 Jan 2027 04.30 WIB"
        );
    }

    #[test]
    fn short_outages_are_less_than_one_minute() {
        let mut alert = recovered("VPS Utama", "Toko");
        alert.started_at = datetime!(2026-12-31 7:05 UTC);
        alert.ended_at = Some(datetime!(2026-12-31 7:05:30 UTC));
        let (_, body) = alert_email(&[alert]);
        assert!(body.contains("mati selama kurang dari 1 menit"));
    }

    #[test]
    fn a_recovery_replaces_the_down_alert_for_the_same_incident() {
        let down = down("VPS Utama", "Toko", ErrorKind::Timeout);
        let recovered = Alert {
            incident_id: down.incident_id,
            ..recovered("VPS Utama", "Toko")
        };
        let (subject, body) = alert_email(&[down, recovered]);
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
            let (_, body) = alert_email(&[alert]);
            assert!(body.contains(cause));
        }
    }
}
