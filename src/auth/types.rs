use serde::{Deserialize, Serialize};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum AuthType {
    KiroDesktop,
    AwsSsoOidc,
    KiroCli,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Credentials {
    pub refresh_token: String,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub access_token: Option<String>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<String>,

    #[serde(skip)]
    pub region: String,
}

impl Credentials {
    pub fn expires_at_system_time(&self) -> Option<SystemTime> {
        parse_iso8601(self.expires_at.as_deref()?)
    }

    #[allow(dead_code)]
    pub fn set_expires_at_from_secs(&mut self, secs_from_now: u64) {
        let expires = SystemTime::now() + Duration::from_secs(secs_from_now);
        self.expires_at = Some(format_iso8601(expires));
    }

    #[allow(dead_code)]
    pub fn is_expired(&self) -> bool {
        match self.expires_at_system_time() {
            Some(t) => SystemTime::now() >= t,
            None => true,
        }
    }

    pub fn should_refresh(&self, threshold_secs: u64) -> bool {
        match self.expires_at_system_time() {
            Some(expires_at) => {
                let threshold = Duration::from_secs(threshold_secs);
                match expires_at.duration_since(SystemTime::now()) {
                    Ok(remaining) => remaining < threshold,
                    Err(_) => true,
                }
            }
            None => true,
        }
    }
}

pub fn parse_iso8601(s: &str) -> Option<SystemTime> {
    let s = s.trim_end_matches('Z');
    let s = s.replace('T', " ");
    let parts: Vec<&str> = s.splitn(2, '.').collect();
    let datetime_str = parts[0];

    let halves: Vec<&str> = datetime_str.split(' ').collect();
    if halves.len() != 2 {
        return None;
    }

    let date_parts: Vec<u32> = halves[0]
        .split('-')
        .filter_map(|p| p.parse().ok())
        .collect();
    let time_parts: Vec<u32> = halves[1]
        .split(':')
        .filter_map(|p| p.parse().ok())
        .collect();

    if date_parts.len() != 3 || time_parts.len() != 3 {
        return None;
    }

    let days = days_from_ymd(date_parts[0], date_parts[1], date_parts[2])?;
    let secs = days as u64 * 86400
        + time_parts[0] as u64 * 3600
        + time_parts[1] as u64 * 60
        + time_parts[2] as u64;

    Some(UNIX_EPOCH + Duration::from_secs(secs))
}

pub fn format_iso8601(t: SystemTime) -> String {
    let secs = t.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let (year, month, day, hour, min, sec) = secs_to_ymd_hms(secs);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.000Z",
        year, month, day, hour, min, sec
    )
}

fn days_from_ymd(year: u32, month: u32, day: u32) -> Option<u32> {
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let y = year as i64;
    let m = month as i64;
    let d = day as i64;
    let jdn = (1461 * (y + 4800 + (m - 14) / 12)) / 4 + (367 * (m - 2 - 12 * ((m - 14) / 12))) / 12
        - (3 * ((y + 4900 + (m - 14) / 12) / 100)) / 4
        + d
        - 32075;
    let unix_epoch_jdn: i64 = 2440588;
    Some((jdn - unix_epoch_jdn) as u32)
}

fn secs_to_ymd_hms(secs: u64) -> (u32, u32, u32, u32, u32, u32) {
    let sec = (secs % 60) as u32;
    let min = ((secs / 60) % 60) as u32;
    let hour = ((secs / 3600) % 24) as u32;
    let days = secs / 86400;

    let mut y = 1970u32;
    let mut remaining = days;
    loop {
        let days_in_year = if is_leap(y) { 366 } else { 365 };
        if remaining < days_in_year {
            break;
        }
        remaining -= days_in_year;
        y += 1;
    }

    let month_days: [u64; 12] = [
        31,
        if is_leap(y) { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let mut m = 1u32;
    for (i, &md) in month_days.iter().enumerate() {
        if remaining < md {
            m = i as u32 + 1;
            break;
        }
        remaining -= md;
    }
    let d = (remaining + 1) as u32;

    (y, m, d, hour, min, sec)
}

fn is_leap(y: u32) -> bool {
    (y.is_multiple_of(4) && !y.is_multiple_of(100)) || y.is_multiple_of(400)
}

#[derive(Debug, Deserialize)]
pub struct KiroDesktopTokenResponse {
    #[serde(rename = "accessToken")]
    pub access_token: String,

    #[serde(rename = "expiresIn")]
    pub expires_in: u64,
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
pub struct AwsSsoTokenResponse {
    pub access_token: String,
    pub expires_in: u64,
    pub token_type: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_iso8601_roundtrip() {
        let now = SystemTime::now();
        let formatted = format_iso8601(now);
        let parsed = parse_iso8601(&formatted).expect("should parse");
        let a = now.duration_since(UNIX_EPOCH).unwrap().as_secs();
        let b = parsed.duration_since(UNIX_EPOCH).unwrap().as_secs();
        assert!(a.abs_diff(b) < 2, "roundtrip within 1 second");
    }

    #[test]
    fn test_parse_kiro_timestamp() {
        let t = parse_iso8601("2026-05-17T12:00:00.000Z").unwrap();
        let secs = t.duration_since(UNIX_EPOCH).unwrap().as_secs();
        assert!(secs > 1_700_000_000);
    }

    #[test]
    fn test_credentials_camelcase_serde() {
        let mut creds = Credentials {
            refresh_token: "rt_test".into(),
            access_token: Some("at_test".into()),
            expires_at: None,
            client_id: None,
            client_secret: None,
            region: "us-east-1".into(),
        };
        creds.set_expires_at_from_secs(3600);

        let json = serde_json::to_string(&creds).unwrap();
        assert!(json.contains("refreshToken"), "must be camelCase");
        assert!(json.contains("accessToken"), "must be camelCase");
        assert!(json.contains("expiresAt"), "must be camelCase");
        assert!(!json.contains("region"), "region must be skipped");

        let parsed: Credentials = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.refresh_token, "rt_test");
        assert_eq!(parsed.access_token.as_deref(), Some("at_test"));
        assert!(parsed.expires_at.is_some());
    }

    #[test]
    fn test_load_kiro_desktop_format() {
        let json =
            r#"{"refreshToken":"rt","accessToken":"at","expiresAt":"2030-01-01T00:00:00.000Z"}"#;
        let creds: Credentials = serde_json::from_str(json).unwrap();
        assert_eq!(creds.refresh_token, "rt");
        assert_eq!(creds.access_token.as_deref(), Some("at"));
        assert!(creds.expires_at_system_time().is_some());
    }

    #[test]
    fn test_should_refresh() {
        let mut creds = Credentials {
            refresh_token: "test".into(),
            access_token: None,
            expires_at: None,
            client_id: None,
            client_secret: None,
            region: "us-east-1".into(),
        };
        assert!(creds.should_refresh(600), "no expiry → refresh");

        creds.set_expires_at_from_secs(3600);
        assert!(
            !creds.should_refresh(60),
            "1h left, 60s threshold → no refresh"
        );
        assert!(
            creds.should_refresh(7200),
            "1h left, 2h threshold → refresh"
        );
    }
}
