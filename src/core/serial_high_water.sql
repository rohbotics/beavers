CREATE TABLE serial_high_water (
    session_id TEXT NOT NULL REFERENCES sessions(id),
    station_id TEXT NOT NULL,
    number INTEGER NOT NULL CHECK(number >= 0),
    PRIMARY KEY(session_id, station_id)
) WITHOUT ROWID;

CREATE TRIGGER record_historical_serial AFTER INSERT ON revisions
WHEN NEW.kind = 'create' OR json_extract(NEW.payload, '$.change.snapshot.sent.serial') IS NOT NULL
BEGIN
    INSERT INTO serial_high_water(session_id, station_id, number)
        SELECT c.session_id, c.owner_station_id,
               CAST(json_extract(r.payload, '$.change.snapshot.sent.serial') AS INTEGER)
        FROM revisions c JOIN revisions r ON r.contact_id = c.contact_id
        WHERE c.contact_id = NEW.contact_id AND c.kind = 'create'
          AND (NEW.kind = 'create' OR r.id = NEW.id)
          AND json_extract(r.payload, '$.change.snapshot.sent.serial') != ''
          AND json_extract(r.payload, '$.change.snapshot.sent.serial') NOT GLOB '*[^0-9]*'
        ON CONFLICT(session_id, station_id) DO UPDATE SET number = MAX(number, excluded.number);
END;
