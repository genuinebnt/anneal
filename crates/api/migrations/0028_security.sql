-- The Security section's progress (docs/SECURITY.md). New tables only. Ids are step and lesson ids from content/security, which never change.
--
-- One row per step that was touched: solved or not, which of its tasks are ticked, and the owner's notes. `solved_at` is NULL
-- again when a step is marked unsolved; security_events keeps that it had been solved.
CREATE TABLE security_steps (
    step_id    text PRIMARY KEY,
    solved_at  timestamptz,
    tasks      jsonb       NOT NULL DEFAULT '[]'::jsonb,
    note       text        NOT NULL DEFAULT '',
    updated_at timestamptz NOT NULL DEFAULT now()
);

-- Lessons marked as read.
CREATE TABLE security_lessons (
    lesson_id  text PRIMARY KEY,
    read_at    timestamptz,
    updated_at timestamptz NOT NULL DEFAULT now()
);

-- Readiness checks the owner says they pass, by the level the check stands before.
CREATE TABLE security_checks (
    level      int PRIMARY KEY CHECK (level > 0),
    passed_at  timestamptz,
    updated_at timestamptz NOT NULL DEFAULT now()
);

-- What happened and when. Rows are added, never changed.
CREATE TABLE security_events (
    id   bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    at   timestamptz NOT NULL DEFAULT now(),
    day  date        NOT NULL,
    kind text        NOT NULL CHECK (kind IN ('solved', 'unsolved', 'read', 'unread', 'passed', 'unpassed')),
    item text        NOT NULL
);
CREATE INDEX security_events_by_day ON security_events (day);
CREATE INDEX security_events_by_item ON security_events (item);
