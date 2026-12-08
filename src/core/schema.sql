CREATE TABLE schema_migrations (
    version INTEGER PRIMARY KEY,
    migration_sql TEXT NOT NULL
);
CREATE TABLE local_identity (
    singleton INTEGER PRIMARY KEY CHECK(singleton = 1),
    payload BLOB NOT NULL
);
CREATE TABLE sessions (
    id TEXT PRIMARY KEY NOT NULL,
    payload BLOB NOT NULL
);
CREATE TABLE revisions (
    id TEXT PRIMARY KEY NOT NULL,
    contact_id TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('create','set','delete')),
    session_id TEXT REFERENCES sessions(id),
    owner_station_id TEXT,
    payload BLOB NOT NULL,
    CHECK((kind='create' AND session_id IS NOT NULL AND owner_station_id IS NOT NULL)
       OR (kind!='create' AND session_id IS NULL AND owner_station_id IS NULL)),
    UNIQUE(contact_id, id)
);
CREATE UNIQUE INDEX one_contact_creation ON revisions(contact_id) WHERE kind='create';
CREATE INDEX revisions_contact ON revisions(contact_id);
CREATE INDEX creations_session ON revisions(session_id,contact_id) WHERE kind='create';
CREATE TABLE revision_parents (
    contact_id TEXT NOT NULL,
    child_id TEXT NOT NULL,
    parent_id TEXT NOT NULL,
    PRIMARY KEY(child_id, parent_id),
    CHECK(child_id != parent_id),
    FOREIGN KEY(contact_id, child_id) REFERENCES revisions(contact_id, id) DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY(contact_id, parent_id) REFERENCES revisions(contact_id, id) DEFERRABLE INITIALLY DEFERRED
);
CREATE INDEX parents_reverse ON revision_parents(parent_id, child_id);
CREATE TABLE contact_projection (
    contact_id TEXT PRIMARY KEY NOT NULL,
    session_id TEXT NOT NULL REFERENCES sessions(id),
    selected_revision TEXT NOT NULL REFERENCES revisions(id),
    deleted INTEGER NOT NULL CHECK(deleted IN (0,1)),
    occurred_at TEXT,
    normalized_callsign TEXT,
    frequency_hz INTEGER,
    resolver_version INTEGER NOT NULL,
    payload BLOB NOT NULL,
    FOREIGN KEY(contact_id,selected_revision) REFERENCES revisions(contact_id,id)
);
CREATE INDEX projection_time ON contact_projection(session_id, occurred_at DESC, contact_id);
CREATE INDEX projection_call ON contact_projection(session_id, normalized_callsign);
CREATE TABLE projection_heads (
    contact_id TEXT NOT NULL,
    revision_id TEXT NOT NULL REFERENCES revisions(id),
    PRIMARY KEY(contact_id, revision_id),
    FOREIGN KEY(contact_id,revision_id) REFERENCES revisions(contact_id,id)
);
CREATE TABLE draft_workspaces (
    id TEXT PRIMARY KEY NOT NULL,
    session_id TEXT NOT NULL REFERENCES sessions(id),
    generation INTEGER NOT NULL CHECK(generation >= 0),
    payload BLOB NOT NULL
);
CREATE INDEX workspaces_session ON draft_workspaces(session_id);
CREATE TABLE local_journal (
    sequence INTEGER PRIMARY KEY AUTOINCREMENT,
    object_kind TEXT NOT NULL CHECK(object_kind IN ('session','revision')),
    object_id TEXT NOT NULL,
    UNIQUE(object_kind, object_id)
);
CREATE TABLE request_receipts (
    request_id TEXT PRIMARY KEY NOT NULL,
    command BLOB NOT NULL,
    result BLOB NOT NULL
);
CREATE TRIGGER immutable_session_update BEFORE UPDATE ON sessions BEGIN SELECT RAISE(ABORT,'immutable session'); END;
CREATE TRIGGER immutable_session_delete BEFORE DELETE ON sessions BEGIN SELECT RAISE(ABORT,'immutable session'); END;
CREATE TRIGGER immutable_revision_update BEFORE UPDATE ON revisions BEGIN SELECT RAISE(ABORT,'immutable revision'); END;
CREATE TRIGGER immutable_revision_delete BEFORE DELETE ON revisions BEGIN SELECT RAISE(ABORT,'immutable revision'); END;
CREATE TRIGGER immutable_parent_update BEFORE UPDATE ON revision_parents BEGIN SELECT RAISE(ABORT,'immutable parent'); END;
CREATE TRIGGER immutable_parent_delete BEFORE DELETE ON revision_parents BEGIN SELECT RAISE(ABORT,'immutable parent'); END;
CREATE TRIGGER immutable_journal_update BEFORE UPDATE ON local_journal BEGIN SELECT RAISE(ABORT,'immutable journal'); END;
CREATE TRIGGER immutable_journal_delete BEFORE DELETE ON local_journal BEGIN SELECT RAISE(ABORT,'immutable journal'); END;
CREATE TRIGGER immutable_receipt_update BEFORE UPDATE ON request_receipts BEGIN SELECT RAISE(ABORT,'immutable receipt'); END;
CREATE TRIGGER immutable_receipt_delete BEFORE DELETE ON request_receipts BEGIN SELECT RAISE(ABORT,'immutable receipt'); END;
CREATE TABLE desktop_state (singleton INTEGER PRIMARY KEY CHECK(singleton=1), active_session_id TEXT NOT NULL REFERENCES sessions(id));
CREATE TABLE serial_allocations (
 id TEXT PRIMARY KEY NOT NULL, session_id TEXT NOT NULL REFERENCES sessions(id), station_id TEXT NOT NULL,
 workspace_id TEXT NOT NULL REFERENCES draft_workspaces(id) DEFERRABLE INITIALLY DEFERRED,
 number INTEGER NOT NULL CHECK(number>0 AND number<=999999), created_at TEXT NOT NULL,
 UNIQUE(session_id,station_id,number)
);
CREATE TABLE serial_uses (allocation_id TEXT PRIMARY KEY NOT NULL REFERENCES serial_allocations(id), creation_revision_id TEXT NOT NULL UNIQUE REFERENCES revisions(id));
CREATE TABLE serial_abandons (allocation_id TEXT PRIMARY KEY NOT NULL REFERENCES serial_allocations(id), created_at TEXT NOT NULL);
CREATE TABLE report_revisions (id TEXT PRIMARY KEY NOT NULL, session_id TEXT NOT NULL REFERENCES sessions(id), author_station_id TEXT NOT NULL, created_at TEXT NOT NULL, payload BLOB NOT NULL);
CREATE INDEX reports_session ON report_revisions(session_id);
CREATE TABLE report_heads (session_id TEXT PRIMARY KEY NOT NULL REFERENCES sessions(id), revision_id TEXT NOT NULL REFERENCES report_revisions(id));
CREATE TRIGGER immutable_allocation_update BEFORE UPDATE ON serial_allocations BEGIN SELECT RAISE(ABORT,'immutable allocation'); END;
CREATE TRIGGER immutable_allocation_delete BEFORE DELETE ON serial_allocations BEGIN SELECT RAISE(ABORT,'immutable allocation'); END;
CREATE TRIGGER immutable_use_update BEFORE UPDATE ON serial_uses BEGIN SELECT RAISE(ABORT,'immutable serial use'); END;
CREATE TRIGGER immutable_use_delete BEFORE DELETE ON serial_uses BEGIN SELECT RAISE(ABORT,'immutable serial use'); END;
CREATE TRIGGER immutable_abandon_update BEFORE UPDATE ON serial_abandons BEGIN SELECT RAISE(ABORT,'immutable abandonment'); END;
CREATE TRIGGER immutable_abandon_delete BEFORE DELETE ON serial_abandons BEGIN SELECT RAISE(ABORT,'immutable abandonment'); END;
CREATE TRIGGER immutable_report_update BEFORE UPDATE ON report_revisions BEGIN SELECT RAISE(ABORT,'immutable report'); END;
CREATE TRIGGER immutable_report_delete BEFORE DELETE ON report_revisions BEGIN SELECT RAISE(ABORT,'immutable report'); END;
CREATE TABLE people (id TEXT PRIMARY KEY NOT NULL, callsign TEXT NOT NULL UNIQUE);

CREATE INDEX historical_sent_serial ON revisions(CAST(json_extract(payload,'$.change.snapshot.sent.serial') AS INTEGER) DESC);
CREATE TRIGGER immutable_person_update BEFORE UPDATE ON people BEGIN SELECT RAISE(ABORT,'immutable person identity'); END;
CREATE TRIGGER immutable_person_delete BEFORE DELETE ON people BEGIN SELECT RAISE(ABORT,'immutable person identity'); END;
