-- Vim speed tests: one row per test played to the end of its time (a test ended early is not recorded). Its reps are in
-- vim_rep_results like any practice rep (`source = 'practice'`, this `run_key`), so they count towards key stats and review.
-- New table only; rows are added, never changed.
CREATE TABLE vim_speed_tests (
    id        bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    run_key   text        NOT NULL UNIQUE,
    at        timestamptz NOT NULL DEFAULT now(),
    day       date        NOT NULL,
    minutes   smallint    NOT NULL CHECK (minutes IN (1, 3, 5)),
    edits     int         NOT NULL CHECK (edits >= 0),
    at_par    int         NOT NULL CHECK (at_par >= 0),
    skipped   int         NOT NULL CHECK (skipped >= 0),
    keys_over int         NOT NULL CHECK (keys_over >= 0),
    pause_ms  int         CHECK (pause_ms >= 0)
);
