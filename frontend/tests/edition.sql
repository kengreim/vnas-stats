INSERT INTO unwrapped.reports
    (year, start_time, cutoff, latest_observation, calculation_version, schema_version, quality, position_artcc_map, validated_at)
VALUES (2026,'2026-01-01 00:00Z','2026-12-16 12:00Z','2026-12-16 12:00Z','browser-test',3,'{}','{}',now());
INSERT INTO unwrapped.publications SELECT year,report_id,validated_at FROM unwrapped.reports;
INSERT INTO unwrapped.network_stats SELECT report_id, :'fixture'::jsonb -> 'network' FROM unwrapped.publications;
INSERT INTO unwrapped.artcc_stats SELECT report_id,'ZOA','Oakland', :'fixture'::jsonb -> 'area' FROM unwrapped.publications;
INSERT INTO unwrapped.controller_stats SELECT report_id,1234567, :'fixture'::jsonb -> 'controller' FROM unwrapped.publications;
INSERT INTO unwrapped.controller_artcc_stats SELECT report_id,1234567,'ZOA', :'fixture'::jsonb -> 'local' FROM unwrapped.publications;
