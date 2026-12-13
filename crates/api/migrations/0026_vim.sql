-- The Vim tutor's progress (content/vim/README.md, "In the app"). New tables only; rows are added and, for the per-key tables, updated, never deleted.
--
-- One row per rep played: in a lesson or a practice level (`run_key` ties the reps of one run together) or in infinite practice.
-- `rep_id` is `<lesson id>#<n>`. Keys and effort are what was typed; `par` and `par_effort` are the par route's. Effort is in tenths
-- of a plain keystroke (tools/vim/effort.py). Times are milliseconds from the moment the rep was shown.
CREATE TABLE vim_rep_results (
    id           bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    rep_id       text        NOT NULL,
    lesson_id    text        NOT NULL,
    run_key      text,
    source       text        NOT NULL CHECK (source IN ('lesson', 'practice')),
    at           timestamptz NOT NULL DEFAULT now(),
    day          date        NOT NULL,
    done         boolean     NOT NULL,
    skipped      boolean     NOT NULL DEFAULT false,
    keys         int         NOT NULL CHECK (keys >= 0),
    par          int         NOT NULL CHECK (par >= 0),
    effort       int         NOT NULL CHECK (effort >= 0),
    par_effort   int         NOT NULL CHECK (par_effort >= 0),
    ms           int         NOT NULL CHECK (ms >= 0),
    first_key_ms int         CHECK (first_key_ms >= 0),
    ghost_ms     int         NOT NULL CHECK (ghost_ms >= 0),
    stars        smallint    CHECK (stars BETWEEN 0 AND 5),
    stopped      int         NOT NULL DEFAULT 0 CHECK (stopped >= 0),
    typed        jsonb       NOT NULL DEFAULT '[]'::jsonb
);
CREATE INDEX vim_rep_results_by_rep ON vim_rep_results (rep_id);
CREATE INDEX vim_rep_results_by_lesson ON vim_rep_results (lesson_id);
CREATE INDEX vim_rep_results_by_day ON vim_rep_results (day);
CREATE INDEX vim_rep_results_by_run ON vim_rep_results (run_key) WHERE run_key IS NOT NULL;

-- One row per finished (or abandoned and reported) run of a lesson or practice level: the totals the result page shows.
CREATE TABLE vim_lesson_runs (
    id           bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    run_key      text        NOT NULL UNIQUE,
    lesson_id    text        NOT NULL,
    at           timestamptz NOT NULL DEFAULT now(),
    day          date        NOT NULL,
    completed    boolean     NOT NULL,
    stars        smallint    CHECK (stars BETWEEN 0 AND 5),
    reps         int         NOT NULL CHECK (reps >= 0),
    done_reps    int         NOT NULL CHECK (done_reps >= 0),
    keys         int         NOT NULL CHECK (keys >= 0),
    par          int         NOT NULL CHECK (par >= 0),
    ms           int         NOT NULL CHECK (ms >= 0),
    ghost_ms     int         NOT NULL CHECK (ghost_ms >= 0),
    goal_ms      int         NOT NULL CHECK (goal_ms >= 0)
);
CREATE INDEX vim_lesson_runs_by_lesson ON vim_lesson_runs (lesson_id);

-- How long a rep takes when it exercises a key (`3w` and `w` are the key `w`): an exponential moving average (alpha 0.1) of the
-- rep's time, so infinite practice can lean on the slowest keys.
CREATE TABLE vim_key_stats (
    key        text PRIMARY KEY,
    ema_ms     real        NOT NULL,
    samples    int         NOT NULL,
    misses     int         NOT NULL DEFAULT 0,
    updated_at timestamptz NOT NULL DEFAULT now()
);

-- Spaced review of keys: a key used in a rep done over par comes back after 1, 3, 7 and 21 days; a rep over par again restarts it.
-- `stage` counts the reviews passed (4 = learned, `due` NULL).
CREATE TABLE vim_key_reviews (
    key        text PRIMARY KEY,
    stage      smallint    NOT NULL CHECK (stage BETWEEN 0 AND 4),
    due        date,
    lapses     int         NOT NULL DEFAULT 0,
    last_day   date        NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now()
);
