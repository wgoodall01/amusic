-- How often would lengths alone be wrong? Run after match.sql, by match.py --check.

-- step: match decoys
-- 5 CDs that don't exist for each of ours, with as many tracks, and each track's length from any CD of ours. Whatever matches one is wrong
SELECT setseed(0.4);
CREATE TABLE pool AS SELECT row_number() OVER (ORDER BY random()) AS k, length FROM (SELECT unnest(lengths) AS length FROM disc) WHERE length IS NOT NULL;
CREATE TABLE decoy AS
WITH slot AS (SELECT disc_id * 10 + r AS disc_id, tracks, exact, i, lengths[i] IS NOT NULL AS known, 1 + floor(random() * (SELECT count(*) FROM pool))::BIGINT AS k
    FROM (SELECT *, unnest(range(1, tracks + 1)) AS i FROM disc, range(5) x(r) WHERE ordered))
SELECT disc_id, any_value(tracks) AS tracks, any_value(exact) AS exact, true AS ordered, list(CASE WHEN known THEN length END ORDER BY i) AS lengths FROM slot JOIN pool USING (k) GROUP BY 1;
CREATE TABLE decoy_match AS SELECT disc_id, any_value(known) AS known, min(confidence) AS confidence FROM compare('decoy') WHERE confidence IS NOT NULL GROUP BY 1;

-- step: align decoys
CREATE TABLE decoy_some AS SELECT * FROM decoy WHERE disc_id % 20 = 0;
CREATE TABLE decoy_align AS SELECT disc_id, max(known) AS known, min(confidence) AS confidence FROM align('decoy_some') GROUP BY 1;
