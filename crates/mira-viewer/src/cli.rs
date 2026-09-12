use crate::watch::WatchMode;
use clap::{Parser, ValueEnum};
use std::{net::IpAddr, path::PathBuf};

#[derive(Clone, Copy, Debug, ValueEnum)]
pub(crate) enum Ui {
    Tui,
    Web,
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
    #[arg(long, default_value_t = 250, value_parser = clap::value_parser!(u64).range(100..=60000))]
    pub poll_interval: u64,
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
}
