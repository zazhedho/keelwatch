CREATE TABLE user_settings (
    user_id UUID PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    language TEXT NOT NULL CONSTRAINT user_settings_language_check CHECK (language IN ('en', 'id')),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
