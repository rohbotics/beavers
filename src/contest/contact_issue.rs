//! Validation identities are independent of the words shown to an operator.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContactIssue {
    EngineUnavailable,
    InvalidCallsign,
    SelfContact,
    UncertainCopy,
    UnsupportedMode,
    FrequencyBand,
    EventDates,
    ReceivedClass,
    ReceivedSection,
    SentExchange,
    OperatingTimes,
    CqpBand,
    CwPhoneSegment,
    CqpMode,
    ReceivedSerial,
    SentSerial,
    ReceivedLocation,
    NonCaContact,
    CaCounty,
    SentLocation,
    SingleOperator,
    OperatorNotListed,
    MissingOperator,
}
impl ContactIssue {
    pub const ALL: &'static [Self] = &[
        Self::EngineUnavailable,
        Self::InvalidCallsign,
        Self::SelfContact,
        Self::UncertainCopy,
        Self::UnsupportedMode,
        Self::FrequencyBand,
        Self::EventDates,
        Self::ReceivedClass,
        Self::ReceivedSection,
        Self::SentExchange,
        Self::OperatingTimes,
        Self::CqpBand,
        Self::CwPhoneSegment,
        Self::CqpMode,
        Self::ReceivedSerial,
        Self::SentSerial,
        Self::ReceivedLocation,
        Self::NonCaContact,
        Self::CaCounty,
        Self::SentLocation,
        Self::SingleOperator,
        Self::OperatorNotListed,
        Self::MissingOperator,
    ];

    pub fn message(self) -> &'static str {
        match self {
            Self::EngineUnavailable => "Activity evaluation is unavailable.",
            Self::InvalidCallsign => "Check the callsign.",
            Self::SelfContact => "Callsign matches our station.",
            Self::UncertainCopy => "Check the copied exchange.",
            Self::UnsupportedMode => "This mode isn't supported.",
            Self::FrequencyBand => "Frequency doesn't match the band.",
            Self::EventDates => "Outside the contest dates.",
            Self::ReceivedClass => "Check the received class.",
            Self::ReceivedSection => "Check the received section.",
            Self::SentExchange => "Sent exchange doesn't match log setup.",
            Self::OperatingTimes => "Outside the log's operating times.",
            Self::CqpBand => "CQP supports 160, 80, 40, 20, 15 and 10m.",
            Self::CwPhoneSegment => "CW frequency is in a US phone segment.",
            Self::CqpMode => "Use CW or phone for CQP.",
            Self::ReceivedSerial => "Enter a received serial greater than zero.",
            Self::SentSerial => "Sent serial is missing.",
            Self::ReceivedLocation => "Check the received location code.",
            Self::NonCaContact => "CQP contacts must include a CA station.",
            Self::CaCounty => "Use the CA county code, not CA.",
            Self::SentLocation => "Sent location doesn't match log setup.",
            Self::SingleOperator => "SO/SOA requires the same operator and logger.",
            Self::OperatorNotListed => "Operator isn't listed for this log.",
            Self::MissingOperator => "Operator callsign is missing.",
        }
    }
    pub fn needs_review(self) -> bool {
        !matches!(self, Self::EventDates | Self::OperatingTimes)
    }
    pub fn blocks_score(self) -> bool {
        self.needs_review() && self != Self::UncertainCopy
    }
    pub fn blocks_export(self) -> bool {
        matches!(
            self,
            Self::EngineUnavailable
                | Self::FrequencyBand
                | Self::UnsupportedMode
                | Self::CqpMode
                | Self::SingleOperator
                | Self::OperatorNotListed
                | Self::CwPhoneSegment
        )
    }
}
