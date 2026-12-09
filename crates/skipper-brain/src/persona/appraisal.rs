//! What events do to the mood, from `assets/appraisals.toml`.

use std::collections::HashMap;

use super::mood::Levels;

const BUILTIN: &str = include_str!("../../assets/appraisals.toml");

macro_rules! appraisals {
    ($($name:ident => $key:literal,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Appraisal { $($name,)* }

        impl Appraisal {
            pub const ALL: &'static [Appraisal] = &[$(Appraisal::$name,)*];

            fn key(self) -> &'static str {
                match self { $(Appraisal::$name => $key,)* }
            }
        }
    };
}

appraisals! {
    BreakNudgeIgnored => "break_nudge_ignored",
    BreakTaken => "break_taken",
    Thanks => "thanks",
    OfferAccepted => "offer_accepted",
    OfferDismissed => "offer_dismissed",
    CloseFailed => "close_failed",
    LongStretchLate => "long_stretch_late",
    SecurityMail => "security_mail",
    ImportantOverdue => "important_overdue",
    ReminderDone => "reminder_done",
    Manhandled => "manhandled",
    Welcomed => "welcomed",
}

pub struct Table(HashMap<Appraisal, Levels>);

impl Table {
    /// An unknown name is an error, so a typo can't silently do nothing.
    pub fn parse(text: &str) -> Result<Table, String> {
        let raw: HashMap<String, Levels> = toml::from_str(text).map_err(|e| e.to_string())?;
        let mut table = HashMap::new();
        for (name, change) in raw {
            let which = Appraisal::ALL
                .iter()
                .find(|a| a.key() == name)
                .ok_or_else(|| format!("unknown appraisal {name}"))?;
            table.insert(*which, change);
        }
        Ok(Table(table))
    }

    pub fn builtin() -> Table {
        Table::parse(BUILTIN).unwrap_or_else(|e| {
            tracing::error!("appraisals are broken, his mood will not change: {e}");
            Table(HashMap::new())
        })
    }

    pub fn get(&self, which: Appraisal) -> Option<Levels> {
        self.0.get(&which).copied()
    }
}
