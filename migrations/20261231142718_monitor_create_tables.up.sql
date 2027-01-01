CREATE TABLE monitors (
    id UUID PRIMARY KEY,
    owner_id UUID NOT NULL,
    machine_id UUID NOT NULL,
    name TEXT NOT NULL,
    url TEXT NOT NULL,
    expected_status SMALLINT CONSTRAINT monitors_expected_status_check CHECK (expected_status BETWEEN 100 AND 599),
    paused BOOLEAN NOT NULL DEFAULT false,
    state TEXT NOT NULL DEFAULT 'pending' CONSTRAINT monitors_state_check CHECK (state IN ('pending', 'up', 'down')),
    consecutive_failures INTEGER NOT NULL DEFAULT 0,
    first_failure_at TIMESTAMPTZ,
    next_check_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_checked_at TIMESTAMPTZ,
    last_latency_ms INTEGER,
    revision BIGINT NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT monitors_machine_owner_fkey FOREIGN KEY (machine_id, owner_id) REFERENCES machines (id, owner_id) ON DELETE CASCADE
);
CREATE INDEX monitors_owner_idx ON monitors (owner_id, machine_id);
CREATE INDEX monitors_machine_owner_idx ON monitors (machine_id, owner_id);
CREATE INDEX monitors_due_idx ON monitors (next_check_at) WHERE NOT paused;

CREATE TABLE checks (
    monitor_id UUID NOT NULL REFERENCES monitors (id) ON DELETE CASCADE,
    checked_at TIMESTAMPTZ NOT NULL,
    outcome TEXT NOT NULL CONSTRAINT checks_outcome_check CHECK (outcome IN ('up', 'down', 'unknown')),
    status_code SMALLINT,
    latency_ms INTEGER,
    error_kind TEXT,
    PRIMARY KEY (monitor_id, checked_at) INCLUDE (outcome)
);
CREATE INDEX checks_checked_at_idx ON checks (checked_at);

CREATE TABLE incidents (
    id UUID PRIMARY KEY,
    monitor_id UUID NOT NULL REFERENCES monitors (id) ON DELETE CASCADE,
    started_at TIMESTAMPTZ NOT NULL,
    ended_at TIMESTAMPTZ,
    error_kind TEXT NOT NULL,
    status_code SMALLINT
);
CREATE INDEX incidents_monitor_started_idx ON incidents (monitor_id, started_at DESC);
CREATE UNIQUE INDEX incidents_open_key ON incidents (monitor_id) WHERE ended_at IS NULL;

CREATE TABLE alerts (
    id UUID PRIMARY KEY,
    owner_id UUID NOT NULL REFERENCES users (id),
    incident_id UUID NOT NULL REFERENCES incidents (id) ON DELETE CASCADE,
    kind TEXT NOT NULL CONSTRAINT alerts_kind_check CHECK (kind IN ('down', 'recovered')),
    attempts INTEGER NOT NULL DEFAULT 0,
    next_attempt_at TIMESTAMPTZ NOT NULL DEFAULT now() + interval '60 seconds',
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    sent_at TIMESTAMPTZ,
    failed_at TIMESTAMPTZ,
    CONSTRAINT alerts_incident_kind_key UNIQUE (incident_id, kind)
);
CREATE INDEX alerts_waiting_idx ON alerts (next_attempt_at) WHERE sent_at IS NULL AND failed_at IS NULL;
