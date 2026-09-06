/**
 * Derived queries, kept out of the schema on purpose. `WITH_PRELUDE` is a set
 * of CTEs any query can lean on: prepend it and SELECT from whichever you need
 * (SQLite only evaluates the CTEs a statement references).
 *
 *   node_v          every thing: id, kind, name (this one IS a view in the schema)
 *   comp_ancestor   (comp_id, ancestor_id, depth), depth 0 = self
 *   comp_path       (id, work_id, path, depth): "Work › Part › Movement"
 *   knows_about     THE search rule (node_id, about_id): a thing knows about itself,
 *                   the work it belongs to, the recording it is part of, and the
 *                   music it performs
 *   tag_closure     (tag_id, implied_id, depth)
 *   node_tag        effective tags: (node_id, tag_id, depth, inherited, via_id)
 *   node_property   effective properties: own values, else inherited (node_id, key, value, from_id, inherited)
 *   node_link       links of a thing or of anything it knows about
 *   span_interval   spans with effective ends, seconds, and name (own or the comp's)
 *   rec_comp        which recs perform (some of) which comps, ancestors included
 *   span_for_comp   playback resolution: exact | within | superset
 *   rec_duration    (rec_id, length_s, spans, files)
 */
export const WITH_PRELUDE = `WITH RECURSIVE
comp_ancestor(comp_id, ancestor_id, depth) AS (
  SELECT id, id, 0 FROM comp
  UNION ALL
  SELECT a.comp_id, c.parent_id, a.depth + 1 FROM comp_ancestor a JOIN comp c ON c.id = a.ancestor_id WHERE c.parent_id IS NOT NULL
),
comp_path(id, work_id, path, depth) AS (
  SELECT id, id, name, 0 FROM comp WHERE parent_id IS NULL
  UNION ALL
  SELECT c.id, p.work_id, p.path || ' › ' || c.name, p.depth + 1 FROM comp c JOIN comp_path p ON c.parent_id = p.id
),
knows_about(node_id, about_id) AS (
  SELECT id, id FROM node_v WHERE kind <> 'comp'
  UNION
  SELECT comp_id, ancestor_id FROM comp_ancestor
  UNION
  SELECT s.id, ca.ancestor_id FROM span s JOIN comp_ancestor ca ON ca.comp_id = s.comp_id
  UNION
  SELECT s.id, s.rec_id FROM span s
  UNION
  SELECT s.rec_id, s.id FROM span s
  UNION
  SELECT s.rec_id, ca.ancestor_id FROM span s JOIN comp_ancestor ca ON ca.comp_id = s.comp_id
),
tag_closure(tag_id, implied_id, depth) AS (
  SELECT id, id, 0 FROM tag
  UNION
  SELECT c.tag_id, i.implied_tag_id, c.depth + 1 FROM tag_closure c JOIN tag_implication i ON i.tag_id = c.implied_id WHERE c.depth < 16
),
node_tag(node_id, tag_id, depth, inherited, via_id) AS (
  SELECT k.node_id, tc.implied_id, MIN(tc.depth), MIN(k.about_id <> k.node_id), MIN(g.tag_id)
  FROM knows_about k JOIN tagging g ON g.node_id = k.about_id JOIN tag_closure tc ON tc.tag_id = g.tag_id
  GROUP BY k.node_id, tc.implied_id
),
node_property(node_id, key, value, from_id, inherited) AS (
  SELECT k.node_id, p.key, p.value, k.about_id, (k.about_id <> k.node_id)
  FROM knows_about k JOIN property p ON p.node_id = k.about_id
  WHERE k.about_id = k.node_id
     OR NOT EXISTS (SELECT 1 FROM property o WHERE o.node_id = k.node_id AND o.key = p.key)
),
node_link(node_id, link_id, type, on_id, to_id, label, sort_order, other_id, outgoing, inherited) AS (
  SELECT k.node_id, l.id, l.type, l.on_id, l.to_id, l.label, l.sort_order,
         CASE WHEN l.on_id = k.about_id THEN l.to_id ELSE l.on_id END,
         (l.on_id = k.about_id), (k.about_id <> k.node_id)
  FROM knows_about k JOIN link l ON l.on_id = k.about_id OR l.to_id = k.about_id
),
span_interval(id, rec_id, sort_order, media_id, comp_id, name, start_sample, end_sample, to_media_end, length_samples, start_s, end_s, length_s) AS (
  SELECT s.id, s.rec_id, s.sort_order, s.media_id, s.comp_id, COALESCE(s.name, c.name), s.start_sample,
         COALESCE(s.end_sample, m.duration_samples), s.end_sample IS NULL,
         COALESCE(s.end_sample, m.duration_samples) - s.start_sample,
         s.start_sample * 1.0 / m.sample_rate,
         COALESCE(s.end_sample, m.duration_samples) * 1.0 / m.sample_rate,
         (COALESCE(s.end_sample, m.duration_samples) - s.start_sample) * 1.0 / m.sample_rate
  FROM span s JOIN media m ON m.id = s.media_id LEFT JOIN comp c ON c.id = s.comp_id
),
rec_comp(rec_id, comp_id) AS (
  SELECT DISTINCT s.rec_id, ca.ancestor_id FROM span s JOIN comp_ancestor ca ON ca.comp_id = s.comp_id
),
span_for_comp(comp_id, rec_id, span_id, sort_order, relation) AS (
  SELECT c.id, s.rec_id, s.id, s.sort_order,
         CASE WHEN s.comp_id = c.id THEN 'exact'
              WHEN EXISTS (SELECT 1 FROM comp_ancestor a WHERE a.comp_id = s.comp_id AND a.ancestor_id = c.id) THEN 'within'
              ELSE 'superset' END
  FROM comp c JOIN span s
    ON s.comp_id = c.id
    OR s.comp_id IN (SELECT comp_id FROM comp_ancestor WHERE ancestor_id = c.id)
    OR s.comp_id IN (SELECT ancestor_id FROM comp_ancestor WHERE comp_id = c.id)
),
rec_duration(rec_id, length_s, spans, files) AS (
  SELECT rec_id, SUM(length_s), COUNT(*), COUNT(DISTINCT media_id) FROM span_interval GROUP BY rec_id
)
`;

/** Prepend the prelude to a SELECT. */
export const withPrelude = (sql: string) => WITH_PRELUDE + sql;
