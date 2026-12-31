#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    Dns,
    Connect,
    Tls,
    Timeout,
    Status,
    BlockedAddress,
}

impl ErrorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dns => "dns",
            Self::Connect => "connect",
            Self::Tls => "tls",
            Self::Timeout => "timeout",
            Self::Status => "status",
            Self::BlockedAddress => "blocked_address",
        }
    }

    pub fn is_network(self) -> bool {
        matches!(self, Self::Dns | Self::Connect | Self::Tls | Self::Timeout)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Up,
    Down(ErrorKind),
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CheckResult {
    pub outcome: Outcome,
    pub status_code: Option<u16>,
    pub latency_ms: Option<i32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_codes_and_network_failures_are_stable() {
        for (kind, code, network) in [
            (ErrorKind::Dns, "dns", true),
            (ErrorKind::Connect, "connect", true),
            (ErrorKind::Tls, "tls", true),
            (ErrorKind::Timeout, "timeout", true),
            (ErrorKind::Status, "status", false),
            (ErrorKind::BlockedAddress, "blocked_address", false),
        ] {
            assert_eq!(kind.as_str(), code);
            assert_eq!(kind.is_network(), network);
        }
    }
}
