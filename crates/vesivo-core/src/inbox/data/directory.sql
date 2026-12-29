-- The caller prepends a visible CTE. Only sort and group small fields,
-- never store or return the group's message bodies in the index.
, flags AS (
    SELECT tid, mid, seen, created, root,
           mid IN (SELECT value FROM json_each(?5)) AS hit,
           coalesce((tid,mid) IN (SELECT value->>0,value->>1 FROM json_each(?6)),0) AS pending,
           json_extract(msg,'$.msgType')='system' AS system_message,
           json_extract(msg,'$.sender.type')='user' AND json_extract(msg,'$.sender.id')=?7 AS own,
           json_type(msg,'$.mentionsAll')='true' OR EXISTS (
               SELECT 1 FROM json_each(msg,'$.mentionOpenIds') WHERE value=?7
           ) AS mentioned
    FROM visible
), messages_ranked AS (
    SELECT tid, mid, created, root, hit, pending,
           NOT system_message AND own AS mine,
           NOT system_message AND NOT own AND coalesce(mentioned,0) AS at_me,
           row_number() OVER (
               PARTITION BY tid ORDER BY hit DESC, created DESC, seen DESC, mid
           ) AS priority
    FROM flags
), topics AS (
    SELECT tid, max(created) AS latest, count(*) AS size, max(root) AS root,
           max(at_me) AS at_me, max(mine) AS mine, max(pending) AS pending,
           sum(hit) AS hits, max(mid) FILTER (WHERE priority=1) AS preview
    FROM messages_ranked GROUP BY tid HAVING ?5 IS NULL OR sum(hit)>0
), chosen AS (
    SELECT *, row_number() OVER (ORDER BY latest DESC, tid)-1 AS pos
    FROM topics
    WHERE ?8='all' OR (?8='at' AND at_me) OR (?8='pending' AND pending) OR (?8='mine' AND mine)
), summary AS (
    SELECT count(*) AS total, count(*) FILTER (WHERE at_me) AS mentions,
           count(*) FILTER (WHERE pending) AS waiting, count(*) FILTER (WHERE mine) AS own,
           coalesce((SELECT pos/?9*?9 FROM chosen WHERE tid=?10),?11) AS start
    FROM topics
)
SELECT total, mentions, waiting, own, start, tid, latest, size, root, at_me, mine, pending, hits, preview
FROM summary LEFT JOIN chosen ON pos>=start AND pos<start+?9
ORDER BY pos
