CREATE TABLE widget_notes (
    id INTEGER PRIMARY KEY,
    widget_id INTEGER NOT NULL REFERENCES widgets (id),
    note TEXT NOT NULL
);
