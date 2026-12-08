use super::*;

const DEFINITION_VERSION: u32 = 1;

/// Wire format for configured logs. The outer SessionDefinition continues to
/// carry the display name and searchable station metadata.
#[derive(Serialize, Deserialize)]
struct LogDefinition {
    definition_version: u32,
    station: Station,
    activity: Activity,
    settings: Settings,
}

#[derive(Serialize, Deserialize)]
struct Station {
    callsign: String,
    operators: Vec<String>,
    logger: String,
}

#[derive(Serialize, Deserialize)]
struct Activity {
    kind: Contest,
    package: Option<crate::activity::PackageSnapshot>,
    year: u32,
    rules_version: String,
    rules_source: String,
}

#[derive(Serialize, Deserialize)]
struct Settings {
    category: String,
    location: String,
    station_region: String,
    park_snapshot: Option<crate::parks::ParkSnapshot>,
    power_watts: u32,
    power_source: PowerSource,
    name: String,
    email: String,
    address: String,
    club: String,
    late_setup: bool,
    operating_start: DateTime<Utc>,
}

pub(super) fn encode(config: &ContestConfig) -> Result<Vec<u8>> {
    canonical_bytes(&LogDefinition {
        definition_version: DEFINITION_VERSION,
        station: Station {
            callsign: config.callsign.clone(),
            operators: config.operators.clone(),
            logger: config.logger.clone(),
        },
        activity: Activity {
            kind: config.contest,
            package: config.package.clone(),
            year: config.year,
            rules_version: config.rules_version.clone(),
            rules_source: config.rules_source.clone(),
        },
        settings: Settings {
            category: config.category.clone(),
            location: config.location.clone(),
            station_region: config.station_region.clone(),
            park_snapshot: config.park_snapshot.clone(),
            power_watts: config.power_watts,
            power_source: config.power_source,
            name: config.name.clone(),
            email: config.email.clone(),
            address: config.address.clone(),
            club: config.club.clone(),
            late_setup: config.late_setup,
            operating_start: config.operating_start,
        },
    })
    .map_err(Into::into)
}

pub(super) fn decode(bytes: &[u8]) -> Result<ContestConfig> {
    let value: serde_json::Value = serde_json::from_slice(bytes)?;
    let Some(version) = value.get("definition_version") else {
        return Ok(serde_json::from_value(value)?);
    };
    if version.as_u64() != Some(DEFINITION_VERSION.into()) {
        return Err(CoreError::Unsupported(format!(
            "log definition version {version}"
        )));
    }
    let LogDefinition {
        station,
        activity,
        settings,
        ..
    } = serde_json::from_value(value)?;
    Ok(ContestConfig {
        contest: activity.kind,
        package: activity.package,
        year: activity.year,
        rules_version: activity.rules_version,
        rules_source: activity.rules_source,
        callsign: station.callsign,
        operators: station.operators,
        logger: station.logger,
        category: settings.category,
        location: settings.location,
        station_region: settings.station_region,
        park_snapshot: settings.park_snapshot,
        power_watts: settings.power_watts,
        power_source: settings.power_source,
        name: settings.name,
        email: settings.email,
        address: settings.address,
        club: settings.club,
        late_setup: settings.late_setup,
        operating_start: settings.operating_start,
    })
}
