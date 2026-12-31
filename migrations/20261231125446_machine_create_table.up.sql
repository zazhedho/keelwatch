CREATE TABLE machines (
    id UUID PRIMARY KEY,
    owner_id UUID NOT NULL REFERENCES users (id),
    name TEXT NOT NULL,
    note TEXT NOT NULL DEFAULT '',
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT machines_id_owner_key UNIQUE (id, owner_id)
);

CREATE INDEX machines_owner_name_idx ON machines (owner_id, name, id);
