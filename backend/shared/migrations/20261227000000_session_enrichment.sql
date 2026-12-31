-- Opening observations from the controller feed. A NULL artcc_id marks a
-- pre-rollout session that has not been enriched yet. Keep historical IDs
-- independent of the mutable ARTCC directory.
ALTER TABLE controller_sessions
    ADD COLUMN artcc_id text,
    ADD COLUMN primary_facility_id text,
    ADD COLUMN role text,
    ADD COLUMN facility_type text,
    ADD COLUMN primary_frequency integer,
    ADD COLUMN close_reason text;

CREATE INDEX idx_controller_sessions_enrichment_pending ON controller_sessions (start_time)
    WHERE artcc_id IS NULL AND end_time IS NOT NULL;

-- One interval per observed position state, including inactive assignments.
-- The activity flag comes from the position. An open interval has no end_time.
CREATE TABLE controller_position_assignments (
    id uuid PRIMARY KEY,
    controller_session_id uuid NOT NULL REFERENCES controller_sessions(id),
    facility_id text NOT NULL,
    facility_name text NOT NULL,
    position_id text NOT NULL,
    position_name text NOT NULL,
    position_short_name text,
    position_type text NOT NULL,
    radio_name text NOT NULL,
    default_callsign text NOT NULL,
    frequency integer NOT NULL,
    is_primary boolean NOT NULL,
    is_position_active boolean NOT NULL,
    eram_sector_id text,
    stars_subset integer,
    stars_sector_id text,
    stars_area_id text,
    tcp_data_available boolean NOT NULL,
    start_time timestamptz NOT NULL,
    end_time timestamptz CHECK (end_time > start_time),
    duration interval GENERATED ALWAYS AS (end_time - start_time) STORED,
    active_span tstzrange GENERATED ALWAYS AS (tstzrange(start_time, COALESCE(end_time, 'infinity'::timestamptz), '[)')) STORED
);
CREATE UNIQUE INDEX uq_open_controller_position ON controller_position_assignments
    (controller_session_id, position_id) WHERE end_time IS NULL;
CREATE INDEX idx_controller_position_session ON controller_position_assignments
    (controller_session_id, start_time);
CREATE INDEX idx_controller_position_history ON controller_position_assignments
    (position_id, start_time);
CREATE INDEX idx_controller_position_span ON controller_position_assignments USING gist (active_span);

-- Scope a TCP to its position assignment. The same identifier may be used
-- in many different facilities. Store only changes to the assumed set.
CREATE TABLE controller_tcp_assignments (
    id uuid PRIMARY KEY,
    position_assignment_id uuid NOT NULL REFERENCES controller_position_assignments(id),
    tcp text NOT NULL,
    start_time timestamptz NOT NULL,
    end_time timestamptz CHECK (end_time > start_time),
    duration interval GENERATED ALWAYS AS (end_time - start_time) STORED,
    active_span tstzrange GENERATED ALWAYS AS (tstzrange(start_time, COALESCE(end_time, 'infinity'::timestamptz), '[)')) STORED
);
CREATE UNIQUE INDEX uq_open_controller_tcp ON controller_tcp_assignments
    (position_assignment_id, tcp) WHERE end_time IS NULL;
CREATE INDEX idx_controller_tcp_position ON controller_tcp_assignments
    (position_assignment_id, start_time);
CREATE INDEX idx_controller_tcp_span ON controller_tcp_assignments USING gist (active_span);
