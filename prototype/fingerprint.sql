-- The lengths of the tracks of every CD in MusicBrainz, in samples, 44,100 to the second. match.py makes this once for each dump.
-- A release's disc can be here many times: for each table of contents that somebody read off it, and for its track times.

-- step: MusicBrainz's tables of contents
CREATE TABLE medium(release_id BIGINT, medium BIGINT, source VARCHAR, tracks BIGINT, lengths BIGINT[]);
INSERT INTO medium
SELECT DISTINCT release_id, disc, 'toc', len(o) - 1, list_transform(range(1, len(o)), lambda i: (o[i + 1] - o[i]) * 588)
FROM (SELECT release_id, disc, list_append(('[' || trim(offsets, '{}') || ']')::BIGINT[], leadout) AS o FROM mb.disc) WHERE len(o) > 1;

-- step: MusicBrainz's track times
-- match.py runs this 8 times, for $part 0 to 7. All at once needs more than 13 GB of memory
INSERT INTO medium
SELECT release_id, disc, 'times', count(*), list((ms * 44.1)::BIGINT ORDER BY position) FROM mb.track WHERE release_id % 8 = getvariable('part')
GROUP BY 1, 2 HAVING count(ms) = count(*) AND min(position) = 1 AND max(position) = count(*);
