use clap::{Parser, ValueEnum};
use std::{fmt, net::IpAddr, path::PathBuf, time::Duration};

#[derive(Clone, Copy, Debug, ValueEnum)]
pub(crate) enum Ui {
    Tui,
    Web,
}
#[derive(Clone, Copy, Debug, ValueEnum)]
pub(crate) enum WatchMode {
    Native,
    Poll,
}
impl From<WatchMode> for mira_core::WatchMode {
    fn from(value: WatchMode) -> Self {
        match value {
            WatchMode::Native => Self::Native,
            WatchMode::Poll => Self::Poll,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub(crate) enum BaseColor {
    Purple,
    Yellow,
    Red,
    Blue,
    Green,
    #[value(alias = "grey")]
    Gray,
}
impl BaseColor {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Purple => "purple",
            Self::Yellow => "yellow",
            Self::Red => "red",
            Self::Blue => "blue",
            Self::Green => "green",
            Self::Gray => "gray",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PollInterval(Duration);
impl PollInterval {
    const MIN_MILLIS: u64 = 100;
    const MAX_MILLIS: u64 = 60_000;

    pub(crate) const fn duration(self) -> Duration {
        self.0
    }
}
impl Default for PollInterval {
    fn default() -> Self {
        Self(Duration::from_millis(250))
    }
}
impl fmt::Display for PollInterval {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.as_millis().fmt(f)
    }
}
fn parse_poll_interval(value: &str) -> Result<PollInterval, String> {
    let milliseconds = value
        .parse::<u64>()
        .map_err(|_| "poll interval must be an integer number of milliseconds".to_owned())?;
    if !(PollInterval::MIN_MILLIS..=PollInterval::MAX_MILLIS).contains(&milliseconds) {
        return Err(format!(
            "poll interval must be between {} and {} milliseconds",
            PollInterval::MIN_MILLIS,
            PollInterval::MAX_MILLIS
        ));
    }
    Ok(PollInterval(Duration::from_millis(milliseconds)))
}
#[derive(Debug, Parser)]
#[command(
    name = "mira",
    version,
    about = "Read local Markdown in your terminal or browser"
)]
pub(crate) struct Args {
    /// Interface to use (TUI requires an interactive terminal)
    #[arg(long, value_enum, default_value = "tui")]
    pub ui: Ui,
    /// Directory to explore; never searches parents
    #[arg(long, default_value = ".")]
    pub root: PathBuf,
    /// Web bind address (no hostnames; default is loopback)
    #[arg(long, default_value = "127.0.0.1")]
    pub host: IpAddr,
    /// Web TCP port; use 0 to select an available port
    #[arg(long, default_value_t = 3000)]
    pub port: u16,
    /// Explicitly open the Web URL in your browser
    #[arg(long)]
    pub open: bool,
    /// Web base color
    #[arg(long, value_enum, default_value = "purple")]
    pub color: BaseColor,
    /// Include files ignored by .gitignore/.ignore (built-in exclusions remain)
    #[arg(long)]
    pub include_ignored: bool,
    /// Native filesystem notifications or portable content polling
    #[arg(long, value_enum, default_value = "native")]
    pub watch: WatchMode,
    /// Reconciliation interval in milliseconds (100..60000)
    #[arg(long, default_value_t = PollInterval::default(), value_parser = parse_poll_interval)]
    pub poll_interval: PollInterval,
    /// Hide change notices; automatic reloading remains active
    #[arg(long)]
    pub no_notifications: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_base_colors_are_bounded_and_default_to_purple() {
        assert_eq!(
            Args::try_parse_from(["mira"]).unwrap().color,
            BaseColor::Purple
        );
        for (name, expected) in [
            ("yellow", BaseColor::Yellow),
            ("red", BaseColor::Red),
            ("blue", BaseColor::Blue),
            ("green", BaseColor::Green),
            ("gray", BaseColor::Gray),
            ("grey", BaseColor::Gray),
        ] {
            assert_eq!(
                Args::try_parse_from(["mira", "--color", name])
                    .unwrap()
                    .color,
                expected
            );
        }
        assert!(Args::try_parse_from(["mira", "--color", "orange"]).is_err());
    }

    #[test]
    fn poll_interval_is_typed_and_bounded_at_the_cli_boundary() {
        assert_eq!(
            Args::try_parse_from(["mira"])
                .unwrap()
                .poll_interval
                .duration(),
            Duration::from_millis(250)
        );
        for value in ["100", "60000"] {
            assert!(Args::try_parse_from(["mira", "--poll-interval", value]).is_ok());
        }
        for value in ["99", "60001", "1.5", "soon"] {
            assert!(Args::try_parse_from(["mira", "--poll-interval", value]).is_err());
        }
    }
}
